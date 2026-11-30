use std::path::{Path, PathBuf};

use sashiko_renderer::{
    passes::bloom::{Bloom, BloomPrograms},
    shader_assets::ShaderFormat,
};

use crate::Error;

pub(crate) fn default_root() -> PathBuf {
    if cfg!(test) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/bistro/shaders")
    } else {
        PathBuf::from("assets/bistro/shaders")
    }
}

pub(crate) fn load_bloom(root: &Path, api: &str, mode: Bloom) -> Result<BloomPrograms, Error> {
    let format = match api {
        "vulkan" => ShaderFormat::SpirV,
        "d3d12" => ShaderFormat::Dxil,
        "webgpu" => ShaderFormat::Wgsl,
        _ => return Err(format!("unsupported shader backend {api}").into()),
    };
    BloomPrograms::import(mode, format, |module| {
        let path = root
            .join(api)
            .join(format!("{module}.{}", format.extension()));
        std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()).into())
    })
}
