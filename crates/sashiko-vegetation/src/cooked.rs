//! Compact static vegetation vertices shared by offline cook and asset import.
//! Position and UV stay float32. Store each unit direction with ten signed
//! bits per axis and keep the tangent sign in the high bit. The renderer
//! expands once during mesh creation, never during drawing.
use crate::{Error, Vec3, Vertex};

mod catalog;
pub use catalog::*;

/// Order shared by atlas uploads and the two PBR materials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeMap {
    Bark,
    BarkNormal,
    BarkOrm,
    Twigs,
    TwigDetail,
}

impl TreeMap {
    pub const ALL: [Self; 5] = [
        Self::Bark,
        Self::BarkNormal,
        Self::BarkOrm,
        Self::Twigs,
        Self::TwigDetail,
    ];

    /// Tree sprays and herb atlases share the same two image classes.
    pub const FOLIAGE: [Self; 2] = [Self::Twigs, Self::TwigDetail];

    pub const fn side(self) -> usize {
        match self {
            Self::Twigs => 1024,
            _ => 512,
        }
    }

    pub const fn mip_bytes(self) -> usize {
        // Complete square RGBA8 chain down to one texel.
        4 * ((4 * self.side() * self.side() - 1) / 3)
    }

    #[cfg(feature = "renderer")]
    pub fn description(self) -> sashiko_renderer::core::graph::ImageDesc {
        use sashiko_renderer::core::graph::ImageDesc;
        let w = self.side() as u32;
        let mut d = if self.is_srgb() {
            ImageDesc::rgba8_srgb(w, w)
        } else {
            ImageDesc::rgba8(w, w)
        };
        d.mip_levels = w.ilog2() + 1;
        d
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Bark => "bark",
            Self::BarkNormal => "bark-normal",
            Self::BarkOrm => "bark-orm",
            Self::Twigs => "twigs",
            Self::TwigDetail => "twigs-detail",
        }
    }

    pub fn name(self, species: &str) -> String {
        format!("{species}-{}", self.suffix())
    }

    pub fn is_srgb(self) -> bool {
        matches!(self, Self::Bark | Self::Twigs)
    }
}

/// The studio and game share the material recipe. Preview-only ambient fill
/// and the lifetime of texture resources belong to the caller.
#[cfg(feature = "renderer")]
pub fn materials(
    texture: impl Fn(TreeMap) -> sashiko_renderer::material::MaterialTexture,
) -> [sashiko_renderer::material::PbrParams; 2] {
    use sashiko_renderer::material::PbrParams;
    let mut bark = PbrParams::color([1.; 4]);
    bark.textures.base_color = Some(texture(TreeMap::Bark));
    bark.textures.normal = Some(texture(TreeMap::BarkNormal));
    bark.textures.orm = Some(texture(TreeMap::BarkOrm));
    bark.factors.roughness = 1.;
    bark.factors.normal_scale = BARK_NORMAL_SCALE as f32;
    let leaves = foliage_material(TreeMap::FOLIAGE.map(texture));
    [bark, leaves]
}

/// A masked two-sided leaf cluster. Vertex normals describe the whole
/// cluster while individual leaves keep their baked relief and transmission.
#[cfg(feature = "renderer")]
pub fn foliage_material(
    [base, detail]: [sashiko_renderer::material::MaterialTexture; 2],
) -> sashiko_renderer::material::PbrParams {
    sashiko_renderer::material::PbrParams::leaf_cluster(base, detail, ALPHA_CUTOFF as f32)
}

pub const STRIDE: usize = 28;
pub const ALPHA_CUTOFF: f64 = 0.33;
/// Tangent-space relief strength shared by glTF, preview and runtime.
pub const BARK_NORMAL_SCALE: f64 = 0.65;
/// The stem crosses the centre of a spray at this V coordinate inside its cell.
pub const STEM_V: f32 = 0.95;

fn pack(n: Vec3) -> u32 {
    let [x, y, z] = n
        .to_array()
        .map(|v| (v * 511.).round() as i32 as u32 & 1023);
    x | y << 10 | z << 20
}

fn unpack(bits: u32) -> Vec3 {
    [0, 10, 20]
        .map(|i| (((bits >> i) << 22) as i32 >> 22) as f32 / 511.)
        .into()
}

pub fn encode(vertex: &Vertex, scale: f32) -> [u8; STRIDE] {
    let [x, y, z] = (vertex.position * scale).to_array().map(f32::to_bits);
    let [tx, ty, tz, sign] = vertex.tangent;
    let [u, v] = vertex.uv.map(f32::to_bits);
    let tangent = pack(Vec3::new(tx, ty, tz)) | (u32::from(sign < 0.) << 31);
    [x, y, z, pack(vertex.normal), tangent, u, v]
        .map(u32::to_le_bytes)
        .as_flattened()
        .try_into()
        .unwrap()
}

pub struct SurfaceVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
}

pub fn decode(bytes: &[u8; STRIDE]) -> Result<SurfaceVertex, Error> {
    let words = bytes.as_chunks::<4>().0;
    let [x, y, z, n, t, u, v] = std::array::from_fn(|i| u32::from_le_bytes(words[i]));
    let normal = unpack(n);
    let tangent = unpack(t);
    let [x, y, z, u, v] = [x, y, z, u, v].map(f32::from_bits);
    if n >> 30 != 0
        || (t & (1 << 30)) != 0
        || ![x, y, z, u, v].into_iter().all(f32::is_finite)
        || (normal.dot(normal) - 1.).abs() > 0.005
        || (tangent.dot(tangent) - 1.).abs() > 0.005
        || normal.dot(tangent).abs() > 0.005
    {
        return Err(Error::Invalid("packed tree vertex"));
    }
    let normal = normal.normalize_or_zero();
    let [a, b, c] = (tangent - normal * tangent.dot(normal))
        .normalize_or_zero()
        .to_array();
    Ok(SurfaceVertex {
        position: Vec3::new(x, y, z),
        normal,
        tangent: [a, b, c, if t >> 31 == 0 { 1. } else { -1. }],
        uv: [u, v],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_cooked_frame_and_non_finite_uv() {
        let mut bytes = encode(
            &Vertex {
                position: Vec3::X,
                normal: Vec3::Z,
                tangent: [1., 0., 0., -1.],
                uv: [0., 1.],
                wind: [0.; 2],
            },
            1.,
        );
        assert!(decode(&bytes).is_ok());
        bytes[24..].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&bytes).is_err());
        assert!(decode(&[0; STRIDE]).is_err());
    }
}
