//! Logical stages and binding metadata for standard raster shaders.
pub(crate) use sashiko_renderer::shader_binaries::{SAMPLED_FULLSCREEN, sampled};

macro_rules! raster_assets {
    (raster: ($vertex:expr, $fragment:expr), inline_constants: $inline:expr, nonfiltering: $slots:expr $(,)?) => {{
        static ASSETS: crate::core::program::RasterStageAssets =
            crate::core::program::RasterStageAssets {
                vertex: $vertex,
                fragment: $fragment,
                inline_constants: $inline,
                #[cfg(feature = "webgpu")]
                nonfiltering: $slots,
                #[cfg(not(feature = "webgpu"))]
                nonfiltering: &[],
            };
        crate::core::program::ShaderBinaries::named_raster(&ASSETS)
    }};
}
pub(crate) use raster_assets;
