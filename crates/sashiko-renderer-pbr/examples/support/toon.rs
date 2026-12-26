use sashiko_renderer_core::program::{
    BlendState, CompareOp, DepthState, ManagedRasterProgram, RasterShaderStages, ShaderBinaries,
};
#[cfg(all(windows, feature = "d3d12"))]
use sashiko_renderer_core::program::{D3D12InlineConstantBinding, D3D12RasterShaders};
use sashiko_renderer_pbr::material::{AlphaMode, MaterialDefinition, Parameter, Value};

pub fn toon(
    backend: sashiko_renderer_core::runtime::RuntimeConfig,
    blend: bool,
) -> Result<MaterialDefinition, Box<dyn std::error::Error>> {
    use sashiko_renderer_pbr::shader_assets;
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
    shader_assets::verify(format, "toon.frag", &fragment)?;
    let base = ManagedRasterProgram::mesh_hdr();
    let mut desc = base.descriptor();
    desc.shaders = match format {
        #[cfg(feature = "vulkan")]
        shader_assets::ShaderFormat::SpirV => ShaderBinaries::vulkan(RasterShaderStages {
            vertex: include_bytes!(
                "../../../sashiko-renderer-core/shaders/raster/generated/vulkan/mesh.vert.spv"
            ),
            fragment: Some(fragment.as_slice()),
        }),
        #[cfg(all(windows, feature = "d3d12"))]
        shader_assets::ShaderFormat::Dxil => ShaderBinaries::d3d12(D3D12RasterShaders {
            stages: RasterShaderStages {
                vertex: include_bytes!(
                    "../../../sashiko-renderer-core/shaders/raster/generated/d3d12/mesh.vert.dxil"
                ),
                fragment: Some(fragment.as_slice()),
            },
            inline_constants: Some(D3D12InlineConstantBinding {
                register: 0,
                space: 0,
            }),
        }),
        _ => return Err("toon example requires an enabled native backend".into()),
    };
    if blend {
        desc.blend = BlendState::Alpha;
        desc.depth = DepthState::Required {
            compare: CompareOp::Less,
            write: false,
            require_load: true,
        };
    }
    // SAFETY: the unchanged mesh vertex stage consumes its original position/color
    // layout and 80-byte transform/tint. toon.frag reads only TEXCOORD0 and
    // writes a single color, with no descriptors, side effects or indexing.
    let program = unsafe { ManagedRasterProgram::from_trusted_owned_descriptor(desc)? };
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
