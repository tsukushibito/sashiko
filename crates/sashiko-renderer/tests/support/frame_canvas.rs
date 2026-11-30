use sashiko_renderer::{
    canvas::{CanvasFragment, FrameCanvas},
    core::runtime::RuntimeConfig,
    pipeline::PipelineResult,
};

pub fn load(config: RuntimeConfig, image: bool, fill: bool) -> PipelineResult<FrameCanvas> {
    let format = config.shader_format();
    let read = |fragment| read(format, fragment);
    let image = image.then(|| read(CanvasFragment::Image)).transpose()?;
    let fill = fill.then(|| read(CanvasFragment::Fill)).transpose()?;
    Ok(FrameCanvas::import(
        format,
        image.as_deref(),
        fill.as_deref(),
    )?)
}

fn read(
    format: sashiko_renderer::shader_assets::ShaderFormat,
    fragment: CanvasFragment,
) -> std::io::Result<Vec<u8>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/sashiko-renderer/tests/fixtures/shaders")
        .join(format.asset_directory());
    std::fs::read(root.join(format!("{}.{}", fragment.module(), format.extension())))
}

#[allow(dead_code)]
pub fn canvas(
    format: sashiko_renderer::shader_assets::ShaderFormat,
    target: sashiko_renderer::core::ImageFormat,
    fragment: CanvasFragment,
) -> PipelineResult<sashiko_renderer::core::program::ManagedRasterProgram> {
    Ok(fragment.import(format, target, &read(format, fragment)?)?)
}
