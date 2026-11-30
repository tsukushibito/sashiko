//! Import reviewed standard shader modules from application-owned assets.

use sashiko_renderer_core::program::{
    D3D12RasterShaders, RasterShaderStages, ShaderBinaries, ShaderImportError,
};
type RasterBinaries<'a> =
    ShaderBinaries<RasterShaderStages<&'a [u8]>, D3D12RasterShaders<&'a [u8]>>;
use sha2::{Digest, Sha256};

/// Format selected by the application's active rendering backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShaderFormat {
    SpirV,
    Dxil,
    Wgsl,
}

impl ShaderFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::SpirV => "spv",
            Self::Dxil => "dxil",
            Self::Wgsl => "wgsl",
        }
    }

    fn verify(self, name: &str, bytes: &[u8]) -> Result<(), ShaderImportError> {
        let format = self;
        let expected: Option<[u8; 32]> = include!(concat!(env!("OUT_DIR"), "/shader_digests.rs"));
        if expected == Some(Sha256::digest(bytes).into()) {
            Ok(())
        } else {
            Err(ShaderImportError::InvalidDescriptor(
                "unrecognized standard shader bytes",
            ))
        }
    }

    pub(crate) fn raster<'a>(
        self,
        names: (&str, &str),
        vertex: &'a [u8],
        fragment: &'a [u8],
        inline_constants: Option<sashiko_renderer_core::program::D3D12InlineConstantBinding>,
        samplers: &'static [(u32, u32)],
    ) -> Result<RasterBinaries<'a>, ShaderImportError> {
        self.verify(names.0, vertex)?;
        self.verify(names.1, fragment)?;
        let stages = RasterShaderStages {
            vertex,
            fragment: Some(fragment),
        };
        #[cfg(not(feature = "webgpu"))]
        let _ = samplers;
        match self {
            Self::SpirV => Ok(ShaderBinaries::vulkan(stages)),
            Self::Dxil => Ok(ShaderBinaries::d3d12(D3D12RasterShaders {
                stages,
                inline_constants,
            })),
            #[cfg(feature = "webgpu")]
            Self::Wgsl => Ok(ShaderBinaries::webgpu(stages, samplers)),
            #[cfg(not(feature = "webgpu"))]
            Self::Wgsl => Err(ShaderImportError::MissingBinaries),
        }
    }

    pub(crate) fn module<'a>(
        self,
        name: &str,
        bytes: &'a [u8],
        samplers: &'static [(u32, u32)],
    ) -> Result<ShaderBinaries<&'a [u8]>, ShaderImportError> {
        self.verify(name, bytes)?;
        #[cfg(not(feature = "webgpu"))]
        let _ = samplers;
        match self {
            Self::SpirV => Ok(ShaderBinaries::vulkan(bytes)),
            Self::Dxil => Ok(ShaderBinaries::d3d12(bytes)),
            #[cfg(feature = "webgpu")]
            Self::Wgsl => Ok(ShaderBinaries::webgpu(bytes, samplers)),
            #[cfg(not(feature = "webgpu"))]
            Self::Wgsl => Err(ShaderImportError::MissingBinaries),
        }
    }
}
