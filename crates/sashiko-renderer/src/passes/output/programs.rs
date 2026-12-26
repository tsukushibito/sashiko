//! Trusted fragment programs for the standard tone mapping and SDR presets.

use super::{SdrEncoding, SdrOutput};
use crate::shader_binaries::SAMPLED_FULLSCREEN;
use sashiko_renderer_core::ImageFormat;
use sashiko_renderer_core::program::{
    ManagedRasterProgram, RasterParameterLayout, RasterProgramDescriptor, ShaderStages,
    fullscreen_triangle_shaders,
};

/// Standard fullscreen fragment selected by an application's output configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputFragment {
    ToneNeutral,
    Sdr(SdrOutput),
}

impl OutputFragment {
    pub const fn module(self) -> &'static str {
        match self {
            Self::ToneNeutral => "output/tone_neutral.frag",
            Self::Sdr(output) => match (output.encoding, output.fxaa) {
                (SdrEncoding::Srgb, false) => "output/sdr.frag",
                (SdrEncoding::Srgb, true) => "output/sdr_fxaa.frag",
                (SdrEncoding::Linear, false) => "output/sdr_linear.frag",
                (SdrEncoding::Linear, true) => "output/sdr_fxaa_linear.frag",
            },
        }
    }

    /// Pair reviewed application bytes with the core fullscreen vertex stage.
    pub fn import(
        self,
        format: crate::shader_assets::ShaderFormat,
        bytes: &[u8],
    ) -> Result<ManagedRasterProgram, sashiko_renderer_core::program::ShaderImportError> {
        use sashiko_renderer_core::program::D3D12InlineConstantBinding;
        let fragments = crate::shader_assets::module(format, self.module(), bytes, &[])?;
        let (layout, inline) = match self {
            Self::ToneNeutral => (
                &TONE_LAYOUT,
                Some(D3D12InlineConstantBinding {
                    register: 0,
                    space: 0,
                }),
            ),
            Self::Sdr(_) => (&SAMPLED_FULLSCREEN, None),
        };
        let descriptor = RasterProgramDescriptor {
            shaders: fullscreen_triangle_shaders(fragments, inline),
            ..*layout
        };
        // SAFETY: The digest pins this exact variant to its reviewed layout and
        // behavior. Core supplies the matching generated fullscreen vertex stage.
        unsafe { ManagedRasterProgram::from_trusted_owned_descriptor(descriptor) }
    }

    pub(super) const fn metadata(self) -> ManagedRasterProgram {
        static NEUTRAL: RasterProgramDescriptor = TONE_LAYOUT;
        static SDR: RasterProgramDescriptor = SAMPLED_FULLSCREEN;
        let template = match self {
            Self::ToneNeutral => &NEUTRAL,
            Self::Sdr(_) => &SDR,
        };
        // SAFETY: The program describes the reviewed ABI for preparation without
        // a GPU. No backend can execute a metadata-only program.
        unsafe { ManagedRasterProgram::from_trusted_descriptor(template) }
    }
}

pub const TONE_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 4,
        stages: ShaderStages::FRAGMENT,
    },
    color_outputs: &[ImageFormat::Rgba16Float],
    ..SAMPLED_FULLSCREEN
};
