//! Convert cooked textures to renderer descriptors and shared PBR recipes.
use super::{ALPHA_CUTOFF, BARK_NORMAL_SCALE, TreeMap};
use sashiko_renderer_pbr::{
    core::graph::{GraphError, ImageDesc},
    material::{LeafCluster, MaterialTexture, PbrMaterial, graph as ir},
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

/// Keep the same structural recipe for every bark tint. Preview lighting
/// optionally reuses the albedo sample for ambient fill.
pub fn bark(tint: [f32; 3], fill: Option<[f32; 3]>) -> ir::Material {
    let color = ir::texture("bark");
    let orm = ir::texture("orm");
    let mut surface = ir::Material::dielectric()
        .base_color(color.clone().color(tint))
        .normal(ir::NormalMap {
            scale: ir::Factor::Value(BARK_NORMAL_SCALE as f32),
            ..ir::texture("normal").into()
        })
        .roughness(orm.clone().channel(ir::Channel::G));
    surface.ao = orm.channel(ir::Channel::R);
    if let Some(nits) = fill {
        surface.emission_nits = color.color(nits);
    }
    surface
}

pub fn bark_material(
    texture: impl Fn(TreeMap) -> MaterialTexture,
    tint: [f32; 3],
    fill: Option<[f32; 3]>,
) -> Result<PbrMaterial, GraphError> {
    PbrMaterial::bind(
        bark(tint, fill),
        &[
            ("bark", texture(TreeMap::Bark)),
            ("normal", texture(TreeMap::BarkNormal)),
            ("orm", texture(TreeMap::BarkOrm)),
        ],
    )
}

/// A masked two-sided leaf cluster. Vertex normals describe the whole
/// cluster while individual leaves keep their baked relief and transmission.
pub fn foliage_material([base, detail]: [MaterialTexture; 2]) -> LeafCluster {
    LeafCluster::new(base, detail, ALPHA_CUTOFF as f32)
}

impl crate::model::Canopy {
    /// Per-view atlas mips end before neighbouring tiles could bleed.
    pub fn descriptions() -> [ImageDesc; 2] {
        let w = Self::SIDE as u32;
        [ImageDesc::rgba8_srgb(w, w), ImageDesc::rgba8(w, w)].map(|mut d| {
            d.mip_levels = Self::MIPS as u32;
            d
        })
    }

    pub fn surface(fill: Option<[f32; 3]>) -> ir::MaterialGraph {
        let base = ir::texture("color");
        let mut surface = ir::Material::dielectric()
            .base_color(base.clone())
            .roughness(0.84)
            .normal(ir::NormalMap {
                scale: ir::Factor::Value(0.75),
                ..ir::texture("normal").into()
            });
        if let Some(nits) = fill {
            surface.emission_nits = base.clone().color(nits);
        }
        surface.with_coverage(ir::Coverage {
            double_sided: true,
            mode: ir::AlphaMode::Mask,
            opacity: base.channel(ir::Channel::A),
            cutoff: ALPHA_CUTOFF as f32,
        })
    }

    pub fn material(
        [base, normal]: [MaterialTexture; 2],
        fill: Option<[f32; 3]>,
    ) -> Result<PbrMaterial, GraphError> {
        PbrMaterial::bind(Self::surface(fill), &[("color", base), ("normal", normal)])
    }
}

impl crate::Mesh {
    /// The same checked tangent frames feed the preview and runtime renderer.
    pub fn render_mesh(
        &self,
    ) -> sashiko_renderer_pbr::PipelineResult<sashiko_renderer_pbr::mesh::MeshData> {
        use sashiko_renderer_pbr::{mesh::MeshData, pbr::PbrVertex};
        let vertices = self
            .vertices
            .iter()
            .map(|v| PbrVertex::new(v.position.into(), v.normal.into(), v.tangent, v.uv))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(MeshData::surface(&vertices, &self.indices)?)
    }
}
