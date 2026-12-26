#[path = "../../../sashiko-renderer/examples/support/toon_program.rs"]
mod program;
use sashiko_renderer_core::program::ManagedRasterProgram;
use sashiko_renderer_pbr::material::{AlphaMode, MaterialDefinition, Parameter, Value};

pub fn load_program(
    backend: sashiko_renderer_core::runtime::RuntimeConfig,
    blend: bool,
) -> Result<ManagedRasterProgram, Box<dyn std::error::Error>> {
    let format = backend.shader_format();
    let root = std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/sashiko-renderer-pbr/tests/fixtures/shaders")
        });
    let path = root
        .join(format.asset_directory())
        .join(format!("toon.frag.{}", format.extension()));
    let fragment = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    program::import(format, &fragment, blend)
}

pub fn toon(
    backend: sashiko_renderer_core::runtime::RuntimeConfig,
    blend: bool,
) -> Result<MaterialDefinition, Box<dyn std::error::Error>> {
    let program = load_program(backend, blend)?;
    Ok(MaterialDefinition::new(
        program,
        (!blend).then(ManagedRasterProgram::depth_only),
        if blend {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        },
        vec![Parameter::Constant {
            name: "color".into(),
            word: 16,
            default: Value::Color([1.; 4]),
        }],
    )?)
}
