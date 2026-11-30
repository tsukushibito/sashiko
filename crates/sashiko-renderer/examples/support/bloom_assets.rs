use sashiko_renderer::{
    passes::bloom::{Bloom, BloomPrograms},
    shader_assets::ShaderFormat,
};
use sashiko_renderer_core::runtime::RuntimeConfig;
use std::{error::Error, path::PathBuf};

pub fn load(config: &RuntimeConfig, mode: Bloom) -> Result<BloomPrograms, Box<dyn Error>> {
    let (directory, format) = match config {
        #[cfg(feature = "vulkan")]
        RuntimeConfig::Vulkan(_) => ("vulkan", ShaderFormat::SpirV),
        #[cfg(all(windows, feature = "d3d12"))]
        RuntimeConfig::D3D12(_) => ("d3d12", ShaderFormat::Dxil),
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "webgpu"))]
        RuntimeConfig::WebGpu(_) => {
            return Err("native renderer example needs a native backend".into());
        }
    };
    let root = std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/bistro/shaders")
        });
    BloomPrograms::import(mode, format, |name| {
        let path = root
            .join(directory)
            .join(format!("{name}.{}", format.extension()));
        std::fs::read(&path).map_err(|err| format!("{}: {err}", path.display()).into())
    })
}
