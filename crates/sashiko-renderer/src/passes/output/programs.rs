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

/// Import the application's cooked Neutral fragment, pairing it with the
/// built-in fullscreen vertex stage. The digest identifies the reviewed
/// binary and its ABI before any bytes reach the trusted descriptor boundary.
pub fn import_tone_map_neutral(
    fragment: &[u8],
) -> Result<ManagedRasterProgram, sashiko_renderer_core::program::ShaderImportError> {
    use sashiko_renderer_core::program::{
        D3D12InlineConstantBinding, ShaderBinaries, ShaderImportError,
    };
    use sha2::{Digest, Sha256};

    let digest = format!("{:x}", Sha256::digest(fragment));
    let fragments = match digest.as_str() {
        "6efd6ba8f08d3bd1ae5b7ff0a223d170adcea8b05b7639e4b9c4964821feb7f3" => {
            ShaderBinaries::vulkan(fragment)
        }
        "373540105e87d177f70b5c2543d9bed8bf1a891f63e8e418ec7edf8d4c0614ff" => {
            ShaderBinaries::d3d12(fragment)
        }
        _ => {
            return Err(ShaderImportError::InvalidDescriptor(
                "unknown tone_neutral.frag digest",
            ));
        }
    };
    let descriptor = RasterProgramDescriptor {
        shaders: fullscreen_triangle_shaders(
            fragments,
            Some(D3D12InlineConstantBinding {
                register: 0,
                space: 0,
            }),
        ),
        ..TONE_NEUTRAL
    };
    // SAFETY: The identified bytes are the audited Neutral fragment for this
    // exact descriptor. The fullscreen vertex stage is supplied by core.
    unsafe { ManagedRasterProgram::from_trusted_owned_descriptor(descriptor) }
}

pub(crate) const fn film_composite() -> ManagedRasterProgram {
    // SAFETY: The reviewed fullscreen fragment reads two 2D color images, one sky sampler
    // and six float4 constants; it writes a single display-linear HDR target.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(&FILM_COMPOSITE) }
}

pub(super) const fn sdr(output: SdrOutput) -> ManagedRasterProgram {
    let descriptor = match (output.encoding, output.fxaa) {
        (SdrEncoding::Linear, false) => &SDR_LINEAR,
        (SdrEncoding::Linear, true) => &SDR_FXAA_LINEAR,
        (SdrEncoding::Srgb, false) => &SDR_SRGB,
        (SdrEncoding::Srgb, true) => &SDR_FXAA_SRGB,
    };
    // SAFETY: The four reviewed variants share the declared 2D image/sampler
    // and a single color output. FXAA samples LOD zero with a bounded search.
    unsafe { ManagedRasterProgram::from_trusted_descriptor(descriptor) }
}

macro_rules! output_shaders {
    ($name:literal, $inline_constants:expr) => {
        fullscreen_triangle_shaders(
            packaged_shaders!(module: $name, folder: "output/", nonfiltering: &[]),
            $inline_constants,
        )
    };
}

static SDR_SRGB: RasterProgramDescriptor = RasterProgramDescriptor {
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
    shaders: output_shaders!("sdr.frag", None),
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
static TONE_NEUTRAL: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: RasterParameterLayout {
        size: 4,
        stages: ShaderStages::FRAGMENT,
    },
    color_outputs: &[ImageFormat::Rgba16Float],
    shaders: output_shaders!(
        "tone_neutral.frag",
        Some(sashiko_renderer_core::program::D3D12InlineConstantBinding {
            register: 0,
            space: 0
        })
    ),
    ..SDR_SRGB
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
    shaders: fullscreen_triangle_shaders(
        packaged_shaders!(module:"film_composite.frag",folder:"",nonfiltering:&[(0,0)]),
        Some(sashiko_renderer_core::program::D3D12InlineConstantBinding {
            register: 7,
            space: 0,
        }),
    ),
    ..TONE_NEUTRAL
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
macro_rules! display_program {
    ($name:ident,$module:literal,$bytes:expr,$slots:expr,$nonfiltering:expr) => {
        pub(crate) const fn $name() -> ManagedRasterProgram {
            static PROGRAM: RasterProgramDescriptor = RasterProgramDescriptor {
                parameters: RasterParameterLayout {
                    size: $bytes,
                    stages: ShaderStages::FRAGMENT,
                },
                bindings: $slots,
                binding_bytes: &[0; $slots.len()],
                sampling_pairs: &[],
                shaders: fullscreen_triangle_shaders(
            packaged_shaders!(module:$module,folder:"",nonfiltering:$nonfiltering),
                    Some(sashiko_renderer_core::program::D3D12InlineConstantBinding {
                        register: 7,
                        space: 0,
                    }),
                ),
                ..TONE_NEUTRAL
            };
            // SAFETY: Each fullscreen kernel uses the declared read-only images,
            // constants and one color attachment. All texel addresses are bounded.
            unsafe { ManagedRasterProgram::from_trusted_descriptor(&PROGRAM) }
        }
    };
}
display_program!(
    adapt,
    "exposure_adapt.frag",
    12,
    &[sampled(0), sampled(1)],
    &[(0, 0), (0, 1)]
);
display_program!(
    display_neutral,
    "display_curve.frag",
    8,
    &[sampled(0), sampled(1)],
    &[(0, 0), (0, 1)]
);
display_program!(
    display_agx,
    "display_agx.frag",
    8,
    &[sampled(0), sampled(1), sampled(2)],
    &[(0, 0), (0, 1), (0, 2)]
);

pub(crate) const fn meter() -> sashiko_renderer_core::program::ManagedProgram {
    use sashiko_renderer_core::program::{
        ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups, ManagedProgram,
    };
    static PROGRAM: ComputeProgramDescriptor = ComputeProgramDescriptor {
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
        shaders: packaged_shaders!(module:"exposure_meter.comp",folder:"",nonfiltering:&[(0,0)]),
    };
    // SAFETY: One group is dispatched for a single output texel. All 64 lanes
    // reach both barriers and atomically accumulate bounded histogram indices.
    unsafe { ManagedProgram::from_trusted_descriptor(&PROGRAM) }
}
