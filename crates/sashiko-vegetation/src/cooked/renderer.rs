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

impl crate::cook::Canopy {
    /// Per-view atlas mips end before neighbouring tiles could bleed.
    pub fn descriptions() -> [ImageDesc; 2] {
        let w = Self::SIDE as u32;
        [ImageDesc::rgba8_srgb(w, w), ImageDesc::rgba8(w, w)].map(|mut d| {
            d.mip_levels = Self::MIPS as u32;
            d
        })
    }

    pub fn material([base, normal]: [MaterialTexture; 2]) -> PbrParams {
        let mut p = PbrParams::color([1.; 4]);
        p.textures.base_color = Some(base);
        p.textures.normal = Some(normal);
        p.factors.double_sided = true;
        p.factors.roughness = 0.84;
        p.factors.normal_scale = 0.75;
        p.factors.alpha_mode = sashiko_renderer::material::AlphaMode::Mask;
        p.factors.alpha_cutoff = ALPHA_CUTOFF as f32;
        p
    }
}

impl crate::Mesh {
    /// The same checked tangent frames feed the preview and runtime renderer.
    pub fn render_mesh(
        &self,
    ) -> sashiko_renderer::PipelineResult<sashiko_renderer::mesh::MeshData> {
        use sashiko_renderer::{mesh::MeshData, pbr::PbrVertex};
        let vertices = self
            .vertices
            .iter()
            .map(|v| PbrVertex::new(v.position.into(), v.normal.into(), v.tangent, v.uv))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(MeshData::pbr(&vertices, &self.indices)?)
    }
}
