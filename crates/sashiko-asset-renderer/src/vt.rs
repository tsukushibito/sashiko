//! GPU page uploads, lightmaps and texture residency.
use sashiko_asset::vt::*;
mod lightmap;
pub use lightmap::{LightmapFlags, LightmapTiles};
#[cfg(not(target_arch = "wasm32"))]
mod stream;
#[cfg(all(feature = "metrics", not(target_arch = "wasm32")))]
pub use stream::{CacheUsage, Coverage, DebugView};
#[cfg(not(target_arch = "wasm32"))]
pub use stream::{
    RenderAtlas, StreamStats, TextureChoice, TextureId, VirtualPlan, VirtualTextures,
};
