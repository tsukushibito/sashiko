//! World-space PBR decals. Build once when preparing a material. The spatial
//! index, projector frames and paired, filtered tile sheets share **one**
//! linear RGBA8 image. No per-frame list uploads or extra draw passes.
//!
//! An uncoloured wet patch on a horizontal surface, with a soft edge:
//!
//! ```
//! use sashiko_material::{Layer, Material, MaterialGraph, Scope};
//! use sashiko_material::decal::{Atlas, Projector, Texel, SEQUENCE};
//!
//! let tile = (0..32 * 32).map(|i| {
//!     let x = (i % 32) as f32 - 15.5;
//!     let y = (i / 32) as f32 - 15.5;
//!     let alpha = (15. - x.hypot(y)).clamp(0., 1.);
//!     Texel::new([0.5; 3], alpha, [0.; 2], 0.12, 0.)
//! }).collect();
//! let patch = Projector {
//!     center: [2., 0., -3.], size: [0.3, 0.5], half_depth: 0.05,
//!     sequence: 1, stain: 1., f0: 0.0204, ..Default::default()
//! };
//! let atlas = Atlas::pack(32, &[tile], &[patch], 1.)?;
//! let template = MaterialGraph::from(Material::dielectric()).layer(Layer::decals()).compile()?;
//! // Upload all atlas levels and bind the resulting linear texture as ATLAS.
//! let mut instance = template.instantiate();
//! instance.set(Scope::Instance, SEQUENCE, &[1., 1., 0.75])?;
//! # Ok::<(), sashiko_material::MaterialError>(())
//! ```
use crate::{Factor, Layer, Result, Scope, reject};

pub const ATLAS: &str = "decals";
pub const RECEIVER: &str = "decal_receiver";
pub const SEQUENCE: &str = "decal_sequence";

impl Layer {
    /// Standard instance controls. Set the receiver mask once, then optionally
    /// animate `[first, last, opacity]` for numbered projections.
    pub fn decals() -> Self {
        Self::Decals {
            atlas: ATLAS.into(),
            receiver: Factor::Parameter {
                parameter: RECEIVER.into(),
                scope: Scope::Instance,
                default: 255.,
            },
            sequence: Factor::Parameter {
                parameter: SEQUENCE.into(),
                scope: Scope::Instance,
                default: [1., 65535., 1.],
            },
        }
    }
}

/// A pair of texels at the highest resolution. Linear albedo is stored
/// square-root encoded. Normal XY is signed in the projector's UV frame.
#[derive(Clone, Copy, Debug)]
pub struct Texel {
    pub color: [u8; 4],
    pub surface: [u8; 4],
}

fn byte(x: f32) -> u8 {
    (x * 255.).round() as u8
}

impl Texel {
    pub fn new(
        rgb: [f32; 3],
        opacity: f32,
        normal_xy: [f32; 2],
        roughness: f32,
        metallic: f32,
    ) -> Self {
        let [r, g, b] = rgb.map(|v| byte(v.sqrt()));
        let [x, y] = normal_xy.map(|v| (128. + 127. * v).round() as u8);
        Self {
            color: [r, g, b, byte(opacity)],
            surface: [x, y, byte(roughness), byte(metallic)],
        }
    }

    // Weight all material channels by coverage. Empty texels carry no
    // normal or colour across a silhouette, even for subpixel marks.
    fn reduce(p: [Self; 4]) -> Self {
        let weight: f32 = p.iter().map(|t| t.color[3] as f32).sum();
        if weight == 0. {
            return Self::new([0.; 3], 0., [0.; 2], 1., 0.);
        }
        let average = |values: [f32; 4]| {
            values
                .into_iter()
                .zip(&p)
                .map(|(v, t)| v * t.color[3] as f32)
                .sum::<f32>()
                / weight
        };
        // Average linear albedo before encoding the next level.
        let [r, g, b] = std::array::from_fn(|i| {
            average(p.map(|t| (t.color[i] as f32).powi(2)))
                .sqrt()
                .round() as u8
        });
        Self {
            color: [r, g, b, (weight * 0.25).round() as u8],
            surface: std::array::from_fn(|i| average(p.map(|t| t.surface[i] as f32)).round() as u8),
        }
    }
}

/// An oriented box. `normal` points **out** of the receiving surface. U
/// follows `right` projected onto that plane, V follows normal cross U.
/// Input order is painter's order within each cell.
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    pub center: [f32; 3],
    pub normal: [f32; 3],
    pub right: [f32; 3],
    /// Full width and length in world units.
    pub size: [f32; 2],
    pub half_depth: f32,
    pub tile: u8,
    pub receivers: u8,
    /// Zero is always present. Other numbers use the instance sequence.
    pub sequence: u16,
    pub opacity: f32,
    /// Fraction of the underlying normal detail preserved under the stamp.
    pub relief: f32,
    /// Zero replaces albedo. One multiplies the substrate by the tint.
    /// For colourless wetting, use one common RGB factor with a low
    /// roughness and a dielectric `f0` around 0.02.
    pub stain: f32,
    /// Normal-incidence dielectric reflectance, in 0..=1.
    pub f0: f32,
}

impl Default for Projector {
    fn default() -> Self {
        Self {
            center: [0.; 3],
            normal: [0., 1., 0.],
            right: [1., 0., 0.],
            size: [1.; 2],
            half_depth: 0.2,
            tile: 0,
            receivers: 255,
            sequence: 0,
            opacity: 1.,
            relief: 0.,
            stain: 0.,
            f0: 0.04,
        }
    }
}

type Axis = [f32; 3];
fn cross([x, y, z]: Axis, [a, b, c]: Axis) -> Axis {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
fn unit(v: Axis) -> Result<Axis> {
    let length = v[0].hypot(v[1]).hypot(v[2]);
    if !length.is_finite() || length < 1e-6 {
        return reject("invalid decal projection basis");
    }
    Ok(v.map(|x| x / length))
}

const HEADER: usize = 8;
const WORDS: usize = 12;
const MAX_CELLS: usize = 1 << 20;
const MAX_PER_CELL: usize = 64;
const LIMIT: usize = 8192;

struct Record {
    lo: [i32; 2],
    hi: [i32; 2],
    words: [u32; WORDS],
}

impl Projector {
    fn record(self, inv: f32, tiles: usize) -> Result<Record> {
        let [w, h] = self.size;
        let d = self.half_depth;
        if self.tile as usize >= tiles
            || self.receivers == 0
            || ![w, h, d].iter().all(|v| (1e-5..=1e6).contains(v))
            || ![self.opacity, self.relief, self.stain, self.f0]
                .iter()
                .all(|v| (0.0..=1.).contains(v))
            || !self.center.iter().all(|x| (x * inv).abs() < 8_000_000.)
        {
            return reject("invalid decal bounds, tile or material");
        }
        let n = unit(self.normal)?;
        let y = unit(cross(n, unit(self.right)?))?;
        let x = cross(y, n);
        let cell = |i: usize, sign: f32| {
            let reach = 0.5 * (w * x[i].abs() + h * y[i].abs()) + d * n[i].abs();
            ((self.center[i] + sign * reach) * inv).floor() as i32
        };
        let mut words = [0; WORDS];
        words[..3].copy_from_slice(&self.center.map(f32::to_bits));
        words[3] = u32::from_le_bytes([
            self.receivers,
            self.tile,
            byte(self.opacity),
            byte(self.relief),
        ]);
        words[4..7].copy_from_slice(&x.map(|s| (s / w).to_bits()));
        words[7] = d.to_bits();
        words[8..11].copy_from_slice(&y.map(|s| (s / h).to_bits()));
        let [a, b] = self.sequence.to_le_bytes();
        words[11] = u32::from_le_bytes([a, b, byte(self.stain), byte(self.f0)]);
        Ok(Record {
            lo: [cell(0, -1.), cell(2, -1.)],
            hi: [cell(0, 1.), cell(2, 1.)],
            words,
        })
    }
}

/// Upload `pixels` in level order, using the full mip range. The base
/// level starts with an exact byte-addressable directory, see decals.hlsli.
pub struct Atlas {
    pub extent: [u32; 2],
    pub levels: u32,
    pub pixels: Vec<u8>,
}

mod pack;
#[cfg(test)]
mod tests;
