//! Logical stages and binding metadata for application-cooked raster shaders.

use sashiko_renderer_core::{
    ImageFormat,
    program::{
        BindingLayout, BindingType, BlendState, DepthState, RasterParameterLayout,
        RasterProgramDescriptor, SampledImageSamplerPair, ShaderBinaries, ShaderStages,
    },
};

macro_rules! raster_assets {
    (raster: ($vertex:expr, $fragment:expr), inline_constants: $inline:expr, nonfiltering: $slots:expr $(,)?) => {{
        static ASSETS: sashiko_renderer_core::program::RasterStageAssets =
            sashiko_renderer_core::program::RasterStageAssets {
                vertex: $vertex,
                fragment: $fragment,
                inline_constants: $inline,
                #[cfg(feature = "webgpu")]
                nonfiltering: $slots,
                #[cfg(not(feature = "webgpu"))]
                nonfiltering: &[],
            };
        sashiko_renderer_core::program::ShaderBinaries::named_raster(&ASSETS)
    }};
}
pub(crate) use raster_assets;

pub(crate) const fn sampled(binding: u32) -> BindingLayout {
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
pub(crate) const SAMPLED_FULLSCREEN: RasterProgramDescriptor<'static> = RasterProgramDescriptor {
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
