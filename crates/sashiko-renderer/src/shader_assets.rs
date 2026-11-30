//! Import reviewed standard shader modules from application-owned assets.

use sashiko_renderer_core::program::{ShaderBinaries, ShaderImportError};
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

    pub(crate) fn module<'a>(
        self,
        name: &str,
        bytes: &'a [u8],
        samplers: &'static [(u32, u32)],
    ) -> Result<ShaderBinaries<&'a [u8]>, ShaderImportError> {
        let format = self;
        let expected: Option<[u8; 32]> = include!(concat!(env!("OUT_DIR"), "/shader_digests.rs"));
        if expected != Some(Sha256::digest(bytes).into()) {
            return Err(ShaderImportError::InvalidDescriptor(
                "unrecognized standard shader bytes",
            ));
        }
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
