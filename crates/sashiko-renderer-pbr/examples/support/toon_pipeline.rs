//! Use the standalone Toon pass with the standard scene's vertex-color assets.
#[path = "../../../sashiko-renderer/examples/support/toon_pipeline.rs"]
pub(crate) mod toon;
use sashiko_renderer_core::graph::GraphError;
use sashiko_renderer_pbr::{
    PipelineResult,
    instance::MaterialSlot,
    material::{MaterialDefinition, MaterialInstance},
    pbr::SceneLimits,
    pipeline::PbrScene,
    view::Matrix4,
};

impl toon::ToonScene for PbrScene {
    fn color(materials: &Self::Materials, slot: MaterialSlot) -> Result<[f32; 4], GraphError> {
        match materials.get(slot)? {
            MaterialInstance::Unlit(material) => Ok(material.color),
            _ => Err(GraphError::invalid_input(
                "ToonPipeline requires a vertex-color material",
            )),
        }
    }
    fn projection(camera: &Self::Camera) -> Matrix4 {
        camera.clip_from_world()
    }
}

pub type ToonPipeline = toon::ToonPipeline<PbrScene>;
pub fn prepare(
    backend: sashiko_renderer_core::runtime::RuntimeConfig,
    _: [u32; 2],
    limits: SceneLimits,
    _: &[MaterialDefinition],
    _: &[sashiko_renderer_pbr::material::graph::MaterialTemplate],
) -> PipelineResult<ToonPipeline> {
    let program = super::views::toon::load_program(backend, false)?;
    Ok(ToonPipeline::new(program, limits.max_draws))
}
