//! Game runtime interfaces shared by Sashiko applications.
//!
//! Input, spatial queries, streaming and environmental queries are available
//! without a graphics backend. Select CPU terrain and vegetation separately.
//! The forest feature integrates vegetation playback with the renderer.

pub mod app;
mod config;
pub mod effects;
pub mod gameplay;
#[cfg(feature = "intro")]
pub mod intro;
#[cfg(all(feature = "terrain", feature = "asset"))]
pub mod landscape;
pub mod save;
pub mod scene;
pub mod space;

pub use app::App;
pub use config::{EngineConfig, FrameThreadPolicy};
pub use sashiko_environment as environment;
pub use sashiko_input as input;
pub use sashiko_math as math;
pub use sashiko_streaming as streaming;
#[cfg(feature = "rendering")]
pub mod rain;

#[cfg(feature = "animation")]
pub mod animation;
#[cfg(feature = "audio")]
pub mod audio;
#[cfg(feature = "asset")]
pub use sashiko_asset as asset;
#[cfg(any(feature = "animation", feature = "physics"))]
pub use sashiko_jobs as jobs;
#[cfg(feature = "physics")]
pub use sashiko_physics as physics;
#[cfg(feature = "terrain")]
pub use sashiko_terrain as terrain;
#[cfg(feature = "vegetation")]
pub use sashiko_vegetation as vegetation;
#[cfg(feature = "vfx")]
pub mod vfx {
    #[cfg(feature = "rendering")]
    pub use sashiko_renderer_pbr::vfx::{VfxLayer, VfxPrograms, VfxTarget};
    pub use sashiko_vfx::*;
}

#[cfg(feature = "rendering")]
pub mod ui;
#[cfg(feature = "rendering")]
pub mod view;
#[cfg(feature = "rendering")]
pub use sashiko_renderer_pbr::{passes::froxel, passes::post as post_process, world};
#[cfg(all(windows, feature = "presentation"))]
pub mod window;

#[cfg(feature = "capture")]
pub mod capture;
#[cfg(feature = "live-inspector")]
pub use sashiko_inspect as inspect;
#[cfg(all(
    windows,
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]
pub mod profiling;
