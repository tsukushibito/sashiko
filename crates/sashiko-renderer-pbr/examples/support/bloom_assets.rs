use sashiko_renderer_core::runtime::RuntimeConfig;
use sashiko_renderer_pbr::{
    passes::bloom::{Bloom, BloomPrograms},
    shader_assets::ShaderFormat,
};
use std::{error::Error, path::PathBuf};

pub fn load(config: &RuntimeConfig, mode: Bloom) -> Result<BloomPrograms, Box<dyn Error>> {
    let format = config.shader_format();
    BloomPrograms::import(mode, format, |name| read(format, name))
}

pub fn read(format: ShaderFormat, name: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let root = root();
    let path = root
        .join(format.asset_directory())
        .join(format!("{name}.{}", format.extension()));
    std::fs::read(&path).map_err(|err| format!("{}: {err}", path.display()).into())
}

pub(super) fn root() -> PathBuf {
    std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/sashiko-renderer-pbr/standard-shaders")
        })
}
