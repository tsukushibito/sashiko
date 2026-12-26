//! The application owns the reviewed bytecode and its ABI.
use sashiko_renderer_core::program::ShaderFormat;
use sashiko_renderer_core::program::{
    BlendState, CompareOp, DepthState, ManagedRasterProgram, RasterShaderStages, ShaderBinaries,
};
#[cfg(all(windows, feature = "d3d12"))]
use sashiko_renderer_core::program::{D3D12InlineConstantBinding, D3D12RasterShaders};
use sha2::{Digest, Sha256};

pub fn import(
    format: ShaderFormat,
    fragment: &[u8],
    blend: bool,
) -> Result<ManagedRasterProgram, Box<dyn std::error::Error>> {
    let expected: [u8; 32] = match format {
        ShaderFormat::SpirV => [
            0xa6, 0x7c, 0x94, 0x8a, 0x76, 0x0f, 0x77, 0x4b, 0x99, 0x44, 0x7f, 0xf6, 0x10, 0x8b,
            0x89, 0x14, 0x6c, 0x7a, 0x75, 0x75, 0x8a, 0xef, 0x2d, 0x4f, 0x74, 0x48, 0xc9, 0x39,
            0x66, 0x5e, 0xe6, 0x0f,
        ],
        ShaderFormat::Dxil => [
            0x6b, 0xd8, 0xd2, 0xa5, 0xd4, 0x28, 0xcd, 0x32, 0x0e, 0x63, 0x57, 0xea, 0xc3, 0x8c,
            0x74, 0x5c, 0x99, 0x7b, 0x2b, 0x09, 0x32, 0xef, 0xa2, 0xff, 0x94, 0x9e, 0x49, 0xd7,
            0x48, 0x48, 0x53, 0x9b,
        ],
        _ => return Err("toon example requires an enabled native backend".into()),
    };
    if Sha256::digest(fragment)[..] != expected {
        return Err("unrecognized toon fragment".into());
    }
    let base = ManagedRasterProgram::mesh_hdr();
    let mut desc = base.descriptor();
    desc.shaders = match format {
        #[cfg(feature = "vulkan")]
        ShaderFormat::SpirV => ShaderBinaries::vulkan(RasterShaderStages {
            vertex: include_bytes!(
                "../../../sashiko-renderer-core/shaders/raster/generated/vulkan/mesh.vert.spv"
            ),
            fragment: Some(fragment),
        }),
        #[cfg(all(windows, feature = "d3d12"))]
        ShaderFormat::Dxil => ShaderBinaries::d3d12(D3D12RasterShaders {
            stages: RasterShaderStages {
                vertex: include_bytes!(
                    "../../../sashiko-renderer-core/shaders/raster/generated/d3d12/mesh.vert.dxil"
                ),
                fragment: Some(fragment),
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
    Ok(program)
}
