//! Logical stages and binding metadata for application-cooked raster shaders.

use sashiko_renderer_core::{
    ImageFormat,
    program::{
        BindingLayout, BindingType, BlendState, DepthState, RasterParameterLayout,
        RasterProgramDescriptor, SampledImageSamplerPair, ShaderBinaries, ShaderStages,
    },
};

pub const fn sampled(binding: u32) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind: BindingType::SampledImage,
        min_size: 0,
        stages: ShaderStages::FRAGMENT,
    }
}

/// Shared fullscreen fragment ABI: one image at t0 and its sampler at s1.
/// Canvas and display passes specialize constants, format and blending.
pub const SAMPLED_FULLSCREEN: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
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
        sampled(0),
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
    shaders: ShaderBinaries::metadata_only(),
};
