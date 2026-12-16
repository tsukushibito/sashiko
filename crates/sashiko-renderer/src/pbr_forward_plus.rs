//! Forward PBR with conservative per-tile, variable-length local-light masks.
use crate::{
    passes::pbr::{ForwardPrograms, TransformTechnique, forward_plus::TileCulling},
    pbr::{
        SceneLimits,
        scene::{DrawMode, PreparedScene},
    },
};
use crate::{pbr::Config, pbr_forward::Prepared};
use sashiko_renderer_core::graph::GraphError;

/// Prepare the standard forward targets, plus culling when local lights are enabled.
pub fn prepare(
    config: Config,
    limits: SceneLimits,
    culling: Option<TileCulling>,
) -> Result<Prepared, GraphError> {
    Ok(Prepared {
        common: PreparedScene::new(
            config,
            limits,
            ForwardPrograms::default(),
            true,
            DrawMode::Indirect,
            Some(TransformTechnique::ForwardPlus),
            culling,
        )?,
    })
}
