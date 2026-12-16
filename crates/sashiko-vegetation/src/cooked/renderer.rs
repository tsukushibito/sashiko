//! Convert cooked textures to renderer descriptors and shared PBR recipes.
use super::{ALPHA_CUTOFF, BARK_NORMAL_SCALE, TreeMap};
use sashiko_renderer::{
    core::graph::ImageDesc,
    material::{MaterialTexture, PbrParams},
};

impl TreeMap {
    pub fn description(self) -> ImageDesc {
        let w = self.side() as u32;
        let mut d = if self.is_srgb() {
            ImageDesc::rgba8_srgb(w, w)
        } else {
            ImageDesc::rgba8(w, w)
        };
        d.mip_levels = w.ilog2() + 1;
        d
    }
}

/// The studio and game share the material recipe. Preview-only ambient fill
/// and the lifetime of texture resources belong to the caller.
pub fn tree_materials(texture: impl Fn(TreeMap) -> MaterialTexture) -> [PbrParams; 2] {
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
pub fn foliage_material([base, detail]: [MaterialTexture; 2]) -> PbrParams {
    PbrParams::leaf_cluster(base, detail, ALPHA_CUTOFF as f32)
}
