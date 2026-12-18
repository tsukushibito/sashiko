#[path = "procedural.rs"]
mod procedural;
use sashiko_renderer::{
    PipelineResult,
    core::runtime::RuntimeConfig,
    passes::output::{OutputFragment, OutputPrograms, SdrOutput},
};

pub fn load(config: RuntimeConfig, output: SdrOutput) -> PipelineResult<OutputPrograms> {
    let format = config.shader_format();
    let root = root().join(format.asset_directory());
    let read = |module: OutputFragment| {
        let path = root.join(format!("{}.{}", module.module(), format.extension()));
        std::fs::read(&path).map_err(|error| {
            std::io::Error::new(
                error.kind(),
                format!("{}: {error}. Run cargo xtask shaders cook --backend {} or set SASHIKO_EXAMPLE_SHADER_ROOT", path.display(), format.asset_directory()),
            )
        })
    };
    Ok(OutputPrograms::import(
        format,
        output,
        &read(OutputFragment::ToneNeutral)?,
        &read(OutputFragment::Sdr(output))?,
    )?)
}

pub(super) fn root() -> std::path::PathBuf {
    std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/sashiko-renderer/standard-shaders")
        })
}

#[allow(dead_code, reason = "shared by standalone examples and GPU fixtures")]
pub fn pbr(
    config: RuntimeConfig,
) -> Result<sashiko_renderer::passes::pbr::PbrShaderAssets, sashiko_renderer::core::graph::GraphError>
{
    procedural::load(config.shader_format(), root())
}
