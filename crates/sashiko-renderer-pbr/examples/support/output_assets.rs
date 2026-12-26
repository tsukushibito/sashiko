#[path = "procedural.rs"]
mod procedural;
#[path = "../../../sashiko-renderer/examples/support/output_assets.rs"]
mod shared;
use sashiko_renderer_pbr::core::runtime::RuntimeConfig;
#[allow(unused_imports, reason = "examples select the output stages they use")]
pub use shared::{load, root};

#[allow(dead_code, reason = "shared by standalone examples and GPU fixtures")]
pub fn pbr(
    config: RuntimeConfig,
) -> Result<
    sashiko_renderer_pbr::passes::pbr::PbrShaderAssets,
    sashiko_renderer_pbr::core::graph::GraphError,
> {
    procedural::load(config.shader_format(), root())
}
