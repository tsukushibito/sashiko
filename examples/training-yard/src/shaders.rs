use sashiko_renderer::{
    canvas::{CanvasFragment, FrameCanvas},
    core::{ImageFormat, program::ManagedRasterProgram},
    passes::output::{OutputFragment, OutputPrograms, SdrOutput},
    pipeline::PipelineResult,
    shader_assets::ShaderFormat,
};
use std::path::{Path, PathBuf};

pub(crate) fn read(format: ShaderFormat, name: &str) -> PipelineResult<Vec<u8>> {
    let assets = std::env::current_exe()?.with_file_name("assets");
    let root = if let Some(root) = std::env::var_os("TRAINING_YARD_SHADER_ROOT") {
        PathBuf::from(root)
    } else if assets.join("shaders").exists() || assets.join("equipment/dist").is_dir() {
        assets.join("shaders")
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/shaders")
    };
    let path = root
        .join(format.asset_directory())
        .join(format!("{name}.{}", format.extension()));
    Ok(std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?)
}

pub(crate) fn output(format: ShaderFormat, options: SdrOutput) -> PipelineResult<OutputPrograms> {
    Ok(OutputPrograms::import(
        format,
        options,
        &read(format, OutputFragment::ToneNeutral.module())?,
        &read(format, OutputFragment::Sdr(options).module())?,
    )?)
}

pub(crate) fn canvas(
    format: ShaderFormat,
    target: ImageFormat,
    fragment: CanvasFragment,
) -> PipelineResult<ManagedRasterProgram> {
    Ok(fragment.import(format, target, &read(format, fragment.module())?)?)
}

pub(crate) fn frame_canvas(
    format: ShaderFormat,
    image: bool,
    fill: bool,
) -> PipelineResult<FrameCanvas> {
    let image = image
        .then(|| read(format, CanvasFragment::Image.module()))
        .transpose()?;
    let fill = fill
        .then(|| read(format, CanvasFragment::Fill.module()))
        .transpose()?;
    Ok(FrameCanvas::import(
        format,
        image.as_deref(),
        fill.as_deref(),
    )?)
}
