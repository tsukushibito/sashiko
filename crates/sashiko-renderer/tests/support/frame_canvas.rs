use sashiko_renderer::{
    canvas::{CanvasFragment, FrameCanvas},
    core::runtime::RuntimeConfig,
    pipeline::PipelineResult,
};

pub fn load(config: RuntimeConfig, image: bool, fill: bool) -> PipelineResult<FrameCanvas> {
    let format = config.shader_format();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/verification/shaders")
        .join(format.asset_directory());
    let read = |fragment: CanvasFragment| {
        std::fs::read(root.join(format!("{}.{}", fragment.module(), format.extension())))
    };
    let image = image.then(|| read(CanvasFragment::Image)).transpose()?;
    let fill = fill.then(|| read(CanvasFragment::Fill)).transpose()?;
    Ok(FrameCanvas::import(
        format,
        image.as_deref(),
        fill.as_deref(),
    )?)
}
