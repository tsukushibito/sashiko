use std::path::{Path, PathBuf};

use sashiko_renderer::{
    passes::bloom::{Bloom, BloomPrograms},
    passes::output::{OutputFragment, OutputPrograms, SdrOutput},
    shader_assets::ShaderFormat,
};

use crate::Error;

pub(crate) fn default_root() -> PathBuf {
    if cfg!(test) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/sashiko-renderer/standard-shaders")
    } else {
        PathBuf::from("crates/sashiko-renderer/standard-shaders")
    }
}

pub(crate) fn load_visibility(
    root: &Path,
    format: ShaderFormat,
) -> Result<sashiko_renderer::passes::visibility::VisibilityProgram, Error> {
    use sashiko_renderer::passes::visibility::VisibilityProgram;
    let bytes = read_module(root, format, VisibilityProgram::MODULE)?;
    Ok(VisibilityProgram::import(format, &bytes)?)
}

pub(crate) fn load_bloom(root: &Path, api: &str, mode: Bloom) -> Result<BloomPrograms, Error> {
    let format = shader_format(api)?;
    BloomPrograms::import(mode, format, |module| read_module(root, format, module))
}

pub(crate) fn load_output(
    root: &Path,
    api: &str,
    options: SdrOutput,
) -> Result<OutputPrograms, Error> {
    let format = shader_format(api)?;
    let tone_map = read_module(root, format, OutputFragment::ToneNeutral.module())?;
    let sdr = read_module(root, format, OutputFragment::Sdr(options).module())?;
    Ok(OutputPrograms::import(format, options, &tone_map, &sdr)?)
}

pub(crate) fn shader_format(api: &str) -> Result<ShaderFormat, Error> {
    Ok(match api {
        "vulkan" => ShaderFormat::SpirV,
        "d3d12" => ShaderFormat::Dxil,
        "webgpu" => ShaderFormat::Wgsl,
        _ => return Err(format!("unsupported shader backend {api}").into()),
    })
}

pub(crate) fn read_module(root: &Path, format: ShaderFormat, name: &str) -> Result<Vec<u8>, Error> {
    let path = root
        .join(format.asset_directory())
        .join(format!("{name}.{}", format.extension()));
    std::fs::read(&path).map_err(|err| format!("{}: {err}", path.display()).into())
}
