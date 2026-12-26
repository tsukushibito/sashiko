//! The native verification fixtures share one independently reviewed inventory.
use sashiko_renderer_pbr::{
    core::graph::GraphError, passes::pbr::PbrShaderAssets, shader_assets::ShaderFormat,
};

pub fn load(
    format: ShaderFormat,
    root: impl AsRef<std::path::Path>,
) -> Result<PbrShaderAssets, GraphError> {
    // SAFETY: Only the procedural.json fixtures built with the reviewed toolchain
    // are authorized here. A shader directory cannot authorize its own stages.
    unsafe {
        PbrShaderAssets::from_reviewed_directory(
            format,
            root,
            include_str!("../../tests/material_graph/procedural.sha256"),
        )
    }
}
