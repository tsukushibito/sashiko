//! Trusted fragment programs for the standard tone mapping and SDR presets.

use super::{SdrEncoding, SdrOutput};
use crate::shader_binaries::packaged_shaders;
use sashiko_renderer_core::ImageFormat;
use sashiko_renderer_core::program::{
    BindingLayout, BindingType, BlendState, DepthState, ManagedRasterProgram,
    RasterParameterLayout, RasterProgramDescriptor, SampledImageSamplerPair, ShaderStages,
    fullscreen_triangle_shaders,
};

pub(super) const fn tone_map_neutral() -> ManagedRasterProgram {
    // SAFETY: The reviewed fragment shader reads one exposure word and the
    // declared texture/sampler at LOD zero, then writes a single HDR color.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&TONE_NEUTRAL) }
}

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
            Self::Sdr(_) => (&SDR_LAYOUT, None),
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
        static SDR: RasterProgramDescriptor = SDR_LAYOUT;
        let template = match self {
            Self::ToneNeutral => &NEUTRAL,
            Self::Sdr(_) => &SDR,
        };
        // SAFETY: The program describes the reviewed ABI for preparation without
        // a GPU. No backend can execute a metadata-only program.
        unsafe { ManagedRasterProgram::from_trusted_descriptor(template) }
    }
}

/// Reviewed sky and physical film composite for an application's target backend.
#[derive(Clone, Debug)]
pub struct FilmProgram(pub(crate) ManagedRasterProgram);

impl FilmProgram {
    pub const MODULE: &'static str = "film_composite.frag";

    pub fn import(
        format: crate::shader_assets::ShaderFormat,
        bytes: &[u8],
    ) -> Result<Self, sashiko_renderer_core::program::ShaderImportError> {
        let stages = crate::shader_assets::module(format, Self::MODULE, bytes, &[(0, 0)])?;
        let shaders = fullscreen_triangle_shaders(
            stages,
            Some(sashiko_renderer_core::program::D3D12InlineConstantBinding {
                register: 7,
                space: 0,
            }),
        );
        // SAFETY: the reviewed fragment digest fixes the sampled images, sky sampler
        // and six inline vectors. Core supplies the matching fullscreen vertex stage.
        Ok(Self(unsafe {
            ManagedRasterProgram::from_trusted_template(&FILM_COMPOSITE, shaders)?
        }))
    }
}

pub(super) const fn sdr(output: SdrOutput) -> ManagedRasterProgram {
    // SAFETY: All variants have the audited SDR texture/sampler and output ABI.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(sdr_layout(output)) }
}

const fn sdr_layout(output: SdrOutput) -> &'static RasterProgramDescriptor<'static> {
    match (output.encoding, output.fxaa) {
        (SdrEncoding::Linear, false) => &SDR_LINEAR,
        (SdrEncoding::Linear, true) => &SDR_FXAA_LINEAR,
        (SdrEncoding::Srgb, false) => &SDR_SRGB,
        (SdrEncoding::Srgb, true) => &SDR_FXAA_SRGB,
    }
}

macro_rules! output_shaders {
    ($name:literal, $inline_constants:expr) => {
        fullscreen_triangle_shaders(
            packaged_shaders!(module: $name, folder: "output/", nonfiltering: &[]),
            $inline_constants,
        )
    };
}

const SDR_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    entry: "main",
    vertex_stride: 0,
    secondary_vertex_stride: 0,
    vertex_attributes: &[],
    parameters: RasterParameterLayout {
        size: 0,
        stages: ShaderStages::EMPTY,
    },
    color_outputs: &[ImageFormat::Rgba8Unorm],
    bindings: &[
        BindingLayout {
            group: 0,
            binding: 0,
            kind: BindingType::SampledImage,
            min_size: 0,
            stages: ShaderStages::FRAGMENT,
        },
        BindingLayout {
            group: 0,
            binding: 1,
            kind: BindingType::Sampler,
            min_size: 0,
            stages: ShaderStages::FRAGMENT,
        },
    ],
    binding_bytes: &[0, 0],
    sampling_pairs: &[SampledImageSamplerPair {
        image_group: 0,
        image_binding: 0,
        sampler_group: 0,
        sampler_binding: 1,
    }],
    blend: BlendState::Replace,
    depth: DepthState::Disabled,
    shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
};
static SDR_SRGB: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: output_shaders!("sdr.frag", None),
    ..SDR_LAYOUT
};
static SDR_LINEAR: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: output_shaders!("sdr_linear.frag", None),
    ..SDR_SRGB
};
static SDR_FXAA_SRGB: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: output_shaders!("sdr_fxaa.frag", None),
    ..SDR_SRGB
};
static SDR_FXAA_LINEAR: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: output_shaders!("sdr_fxaa_linear.frag", None),
    ..SDR_SRGB
};
const TONE_LAYOUT: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 4,
        stages: ShaderStages::FRAGMENT,
    },
    color_outputs: &[ImageFormat::Rgba16Float],
    ..SDR_LAYOUT
};
static TONE_NEUTRAL: RasterProgramDescriptor = RasterProgramDescriptor {
    shaders: output_shaders!(
        "tone_neutral.frag",
        Some(sashiko_renderer_core::program::D3D12InlineConstantBinding {
            register: 0,
            space: 0
        })
    ),
    ..TONE_LAYOUT
};

static FILM_COMPOSITE: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 96,
        stages: ShaderStages::FRAGMENT,
    },
    bindings: &[
        BindingLayout {
            group: 0,
            binding: 0,
            kind: BindingType::SampledImage,
            min_size: 0,
            stages: ShaderStages::FRAGMENT,
        },
        BindingLayout {
            group: 0,
            binding: 1,
            kind: BindingType::SampledImage,
            min_size: 0,
            stages: ShaderStages::FRAGMENT,
        },
        BindingLayout {
            group: 0,
            binding: 2,
            kind: BindingType::Sampler,
            min_size: 0,
            stages: ShaderStages::FRAGMENT,
        },
    ],
    binding_bytes: &[0, 0, 0],
    sampling_pairs: &[SampledImageSamplerPair {
        image_group: 0,
        image_binding: 1,
        sampler_group: 0,
        sampler_binding: 2,
    }],
    ..TONE_LAYOUT
};
const fn sampled(binding: u32) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind: BindingType::SampledImage,
        min_size: 0,
        stages: ShaderStages::FRAGMENT,
    }
}
use sashiko_renderer_core::program::{
    ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups, ManagedProgram,
    ShaderImportError,
};

/// The camera supports switching between automatic and fixed exposure at runtime.
#[derive(Clone, Debug)]
pub struct DisplayPrograms {
    pub(super) meter: ManagedProgram,
    pub(super) adapt: ManagedRasterProgram,
    pub(super) curve: ManagedRasterProgram,
    pub(super) tone_curve: super::ToneCurve,
}

impl DisplayPrograms {
    pub const fn modules(curve: super::ToneCurve) -> [&'static str; 3] {
        [
            "exposure_meter.comp",
            "exposure_adapt.frag",
            match curve {
                super::ToneCurve::Neutral => "display_curve.frag",
                super::ToneCurve::AgX => "display_agx.frag",
            },
        ]
    }

    pub fn import<E: From<ShaderImportError>>(
        tone_curve: super::ToneCurve,
        format: crate::shader_assets::ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        let [meter, adapt, curve] = Self::modules(tone_curve);
        let bytes = read(meter)?;
        let shaders = crate::shader_assets::module(format, meter, &bytes, &[(0, 0)])?;
        // SAFETY: the digest pins the 64-lane histogram to its reviewed dispatch and storage ABI.
        let meter = unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                shaders,
                ..METER
            })
        }?;
        let mut raster = |module, layout, slots| -> Result<_, E> {
            let bytes = read(module)?;
            let stages = crate::shader_assets::module(format, module, &bytes, slots)?;
            let shaders = fullscreen_triangle_shaders(
                stages,
                Some(sashiko_renderer_core::program::D3D12InlineConstantBinding {
                    register: 7,
                    space: 0,
                }),
            );
            // SAFETY: the selected fragment digest fixes its sampled inputs and inline constants.
            Ok(unsafe { ManagedRasterProgram::from_trusted_template(layout, shaders)? })
        };
        let adapt = raster(adapt, &ADAPT, &[(0, 0), (0, 1)])?;
        let curve = match tone_curve {
            super::ToneCurve::Neutral => raster(curve, &DISPLAY, &[(0, 0), (0, 1)])?,
            super::ToneCurve::AgX => raster(curve, &AGX, &[(0, 0), (0, 1), (0, 2)])?,
        };
        Ok(Self {
            meter,
            adapt,
            curve,
            tone_curve,
        })
    }
}

const ADAPT: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 12,
        stages: ShaderStages::FRAGMENT,
    },
    bindings: &[sampled(0), sampled(1)],
    binding_bytes: &[0; 2],
    sampling_pairs: &[],
    ..TONE_LAYOUT
};
const DISPLAY: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 8,
        stages: ShaderStages::FRAGMENT,
    },
    ..ADAPT
};
const AGX: RasterProgramDescriptor = RasterProgramDescriptor {
    bindings: &[sampled(0), sampled(1), sampled(2)],
    binding_bytes: &[0; 3],
    ..DISPLAY
};
const METER: ComputeProgramDescriptor = ComputeProgramDescriptor {
    entry: "main",
    workgroup_size: [64, 1, 1],
    bindings: &[
        BindingLayout {
            stages: ShaderStages::COMPUTE,
            ..sampled(0)
        },
        BindingLayout {
            group: 1,
            binding: 0,
            stages: ShaderStages::COMPUTE,
            kind: BindingType::StorageImageWrite(ImageFormat::Rgba16Float),
            min_size: 0,
        },
    ],
    dispatch: DispatchContract {
        workgroups: DispatchWorkgroups::Image2d {
            group: 1,
            binding: 0,
        },
        bytes: &[0, 0],
    },
    shaders: sashiko_renderer_core::program::ShaderBinaries::metadata_only(),
};
