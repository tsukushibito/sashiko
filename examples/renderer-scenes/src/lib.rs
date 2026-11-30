//! Bistro applications for comparing explicit Graph composition and PBR recipes.

#[cfg(feature = "bake-tool")]
mod bake;
#[cfg(feature = "bake-tool")]
pub use bake::run as run_bake;
mod manual;
mod recipe;
mod shared;

pub use manual::main as run_manual;
pub use recipe::main as run_recipe;

/// Load the geometry shaders used by the native scene capture tools.
#[cfg(any(feature = "scene-viewer", feature = "diffuse-meter"))]
pub fn capture_programs(
    package: &std::path::Path,
    technique: sashiko_renderer::pipeline::Technique,
    backend: sashiko_renderer::core::runtime::RuntimeConfig,
) -> Result<sashiko_renderer::pipeline::GeometryPrograms, Box<dyn std::error::Error>> {
    let format = backend.shader_format();
    // DisplayScene supplies sunlight and baked lighting with no runtime local lights.
    if technique != sashiko_renderer::pipeline::Technique::Deferred {
        return Ok(sashiko_renderer::pipeline::GeometryPrograms::metadata(
            technique, false,
        ));
    }
    let root = std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| package.join("shaders"));
    let library = sashiko_asset::scene::SceneShaders::open(&root, format)?;
    sashiko_renderer::pipeline::GeometryPrograms::import(technique, format, false, |name| {
        library.read(name)
    })
}

type Error = Box<dyn std::error::Error>;
