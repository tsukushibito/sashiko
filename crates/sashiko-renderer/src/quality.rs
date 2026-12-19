//! Additional planes produced by the real opaque and temporal passes.
//! Native modules are embedded only in the development feature. The source
//! application supplies its ordinary reviewed shaders unchanged.
use crate::shader_assets::ShaderFormat;

pub(crate) fn shader(format: ShaderFormat, name: &str) -> Option<&'static [u8]> {
    include!(concat!(env!("OUT_DIR"), "/quality_shaders.rs"))
}

pub(crate) const TOKEN: &str = "QA instance";
pub(crate) const SUN: &str = "QA sunlight";
pub(crate) const DECISION: &str = "QA accumulation";

#[cfg(all(
    feature = "quality-capture",
    windows,
    any(feature = "vulkan", feature = "d3d12")
))]
use crate::{passes::temporal::TemporalHistory, pbr::ViewInput};
#[cfg(all(
    feature = "quality-capture",
    windows,
    any(feature = "vulkan", feature = "d3d12")
))]
use sashiko_renderer_core::graph::ImageHandle;
#[cfg(all(
    feature = "quality-capture",
    windows,
    any(feature = "vulkan", feature = "d3d12")
))]
#[derive(Clone, Copy)]
pub(crate) struct TemporalPlanes {
    pub view: ViewInput,
    pub scene: ImageHandle,
    pub motion: ImageHandle,
    pub next: TemporalHistory,
    pub previous: Option<TemporalHistory>,
    pub decision: ImageHandle,
    pub history: [u32; 2],
    pub jitter: [f32; 2],
    pub previous_jitter: [f32; 2],
}

/// Individual camera candidates after CPU visibility and before batching.
#[derive(Clone, Copy, Debug, Default)]
pub struct OcclusionCounts {
    /// Kept by the previous-frame test.
    pub early: usize,
    /// Deferred, then found visible in the current frame.
    pub recovered: usize,
    /// Hidden by current, fully covered depth tiles.
    pub hidden: usize,
}

/// Raw VSM evidence from the same submission as the opaque sun attachment.
pub struct VirtualCapture<'a> {
    pub origins: [[i32; 2]; 8],
    pub atlas: &'a [u8],
    pub table: &'a [u8],
    pub requests: &'a [u8],
    pub owners: &'a [u8],
}

/// Top-down tightly packed data, borrowed until the next renderer operation.
/// The scene grid matches WindowCapture::scene_depth. History uses the
/// reconstruction grid. Cascades are D32 in near-to-far order.
pub struct QualityCapture<'a> {
    /// Absent on a cold frame or without two-pass camera culling.
    pub occlusion: Option<OcclusionCounts>,
    pub view_projection: [[f32; 4]; 4],
    pub eye: [f32; 3],
    pub pre_exposure: f32,
    pub jitter: [f32; 2],
    pub previous_jitter: [f32; 2],
    pub history_extent: [u32; 2],
    pub shadow_extent: [u32; 2],
    pub reused: [bool; 4],
    /// Linear RGBA16F before resolve.
    pub scene: &'a [u8],
    /// RGBA16F, previous minus current in raster pixels, expected and current linear Z.
    pub motion: &'a [u8],
    /// Little-endian u32 in RGBA8, zero for background or an untagged draw.
    pub identity: &'a [u8],
    /// RGBA16F visibility, cascade/level, blend/fallback and status (0 outside, 1 sampled, 2 missing).
    pub sun: &'a [u8],
    /// RGBA16F, accumulated color and current linear depth.
    pub history: &'a [u8],
    /// RGBA8, sample count, residual, flicker and depth span.
    pub statistics: &'a [u8],
    /// RGBA16F, actual history weight, reason bits and foreground tap offset.
    pub decision: &'a [u8],
    /// Previous RGBA16F and RGBA8, absent on reset.
    pub previous: Option<(&'a [u8], &'a [u8])>,
    pub virtual_shadow: Option<VirtualCapture<'a>>,
    /// Empty slices for VSM.
    pub shadows: [&'a [u8]; 4],
}
