//! The first visible triangle supplies colour and cross-section orientation.
//! Count complete needles along the ray, rather than entry and exit faces.
use super::{Atlas, CELL, Frame, Vec3};

#[derive(Clone, Copy)]
pub(super) struct Facet {
    pub rgb: [f32; 3],
    id: usize,
    axis: Vec3,
    radial: Vec3,
}

impl Facet {
    pub const WOOD: Self = Self {
        rgb: [104., 78., 56.],
        id: 0,
        axis: Vec3::ZERO,
        radial: Vec3::ZERO,
    };
    pub fn wood(rgb: [f32; 3]) -> Self {
        Self { rgb, ..Self::WOOD }
    }
    pub fn needle(frame: &Frame, id: usize, rgb: [f32; 3], dir: Vec3, normal: Vec3) -> Self {
        let local = |d: Vec3| {
            let d = d.normalize_or_zero();
            Vec3::new(d.dot(frame.right), -d.dot(frame.axis), d.dot(frame.front))
        };
        // Use the actual transformed triangle (also valid for unequal axis
        // scales). Orient the visible half of the section toward the bake eye.
        let n = local(normal);
        Self {
            rgb,
            id,
            axis: local(dir),
            radial: if n.z() < 0. { -n } else { n },
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pixel {
    depth: f32,
    top: Facet,
    last: usize,
    layers: u16,
    wood: bool,
}
impl Pixel {
    pub const EMPTY: Self = Self {
        depth: f32::NEG_INFINITY,
        top: Facet::WOOD,
        last: 0,
        layers: 0,
        wood: false,
    };
    pub fn add(&mut self, depth: f32, f: Facet) {
        if f.id == 0 {
            self.wood = true;
        } else if f.id != self.last {
            self.layers = self.layers.saturating_add(1);
            self.last = f.id;
        }
        if depth > self.depth {
            self.depth = depth;
            self.top = f;
        }
    }
    fn transmission(self) -> f32 {
        if self.wood || self.layers == 0 {
            return 0.;
        }
        // A leaf behind the visible one attenuates the forward lobe.
        0.42 * 0.56_f32.powi(i32::from(self.layers) - 1)
    }
}

// Sample the elevation of neighbours over eight azimuths. This is ambient
// visibility within the projected spray, independent of the sun. Ignore the
// same needle, and attenuate close projected crossings far apart in depth.
fn visibility<const SS: usize>(pixels: &[Pixel], i: usize, step: [f32; 2]) -> f32 {
    const { assert!(SS >= 2) };
    let p = pixels[i];
    let mut loss = 0.;
    for (x, y) in [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ] {
        let mut horizon = 0_f32;
        let step2 = (step[0] * x as f32).powi(2) + (step[1] * y as f32).powi(2);
        for radius in [SS / 2, SS, 2 * SS] {
            let q = pixels[i.wrapping_add_signed((x + y * (SS * CELL) as isize) * radius as isize)];
            if q.depth <= p.depth || (q.top.id == p.top.id && p.top.id != 0) {
                continue;
            }
            let h = q.depth - p.depth;
            let r2 = step2 * (radius * radius) as f32;
            let blocked = h * h / (h * h + r2);
            horizon = horizon.max(blocked / (1. + (h / 0.08).powi(2)));
        }
        loss += horizon;
    }
    1. - 0.72 * loss / 8.
}

pub(super) fn resolve<const SS: usize>(
    pixels: &[Pixel],
    frame: &Frame,
    x: usize,
    y: usize,
) -> Option<([[u8; 4]; 3], u8)> {
    let mut hits = 0;
    let mut needles = 0;
    let mut strands = 0;
    let mut rgb = [0.; 3];
    let mut radial = Vec3::ZERO;
    let mut axis = Vec3::ZERO;
    let mut sky = 0.;
    let mut trans = 0.;
    let step = [
        frame.radius / (0.44 * (SS * CELL) as f32),
        frame.length / (0.84 * (SS * CELL) as f32),
    ];
    // Two output texels of gutter on every edge cover the two-texel radius.
    for t in 0..SS {
        let row = (y * SS + t) * (SS * CELL) + x * SS;
        for i in row..row + SS {
            let p = pixels[i];
            if !p.depth.is_finite() {
                continue;
            }
            hits += 1;
            for (out, c) in rgb.iter_mut().zip(p.top.rgb) {
                *out += c * c;
            }
            needles += usize::from(p.top.id != 0);
            // All visible fragments of the same needle share a decision.
            // No per-texel noise or time-varying threshold reaches the GPU.
            if p.top.id != 0
                && super::mix(p.top.id as u64).is_multiple_of(Atlas::STRAND_STEP as u64)
            {
                strands += 1;
            }
            radial += p.top.radial;
            axis += p.top.axis;
            sky += visibility::<SS>(pixels, i, step);
            trans += p.transmission();
        }
    }
    if hits == 0 {
        return None;
    }
    let inv = 1. / hits as f32;
    let [r, g, b] = rgb.map(|v| (v * inv).sqrt().round() as u8);
    let byte = |v: f32| (255. * v.clamp(0., 1.)).round() as u8;
    let signed = |v: f32| byte(0.5 + 0.5 * v * inv);
    Some((
        [
            [r, g, b, byte(hits as f32 / (SS * SS) as f32)],
            [
                signed(radial.x()),
                signed(radial.y()),
                byte(sky * inv),
                byte(trans * inv),
            ],
            [
                signed(axis.x()),
                signed(axis.y()),
                signed(axis.z()),
                byte(needles as f32 * inv),
            ],
        ],
        byte(strands as f32 / (SS * SS) as f32),
    ))
}
#[cfg(test)]
mod tests;
