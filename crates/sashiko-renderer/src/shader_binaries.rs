//! Logical stages and binding metadata for application-cooked raster shaders.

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
