//! Resident clustered vegetation for single-sample HDR scenes.
//! One page is partitioned into sixteen independently versioned blocks.
//! Commands, bins and uploads are bounded at preparation.

mod history;
mod layout;
mod page;
#[allow(unsafe_code)]
mod program;
mod reference;
mod rendering;
mod residency;
mod visibility;
pub(crate) use visibility::levels as depth_levels;

use crate::core::program::{ManagedProgram, ManagedRasterProgram};
pub use layout::{BLOCK_SIZE, CAPACITY};
pub(crate) use layout::{CAMERA, DATA};
pub use page::{Cluster, Material, Plant, WorldPage};
pub(crate) use rendering::Draw;
pub(crate) use residency::State;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// CPU reference culling, with the same indirect encoder and raster as the GPU paths.
    Cpu,
    /// On-device classification and compaction.
    Frustum,
    /// As Frustum, with current-frame occlusion against the opaque scene.
    HiZ,
}

#[derive(Debug, Clone, Copy)]
pub struct WorldView {
    pub visibility: Visibility,
    /// Projected half-width for the switch to the detailed pair of cards.
    pub detail_pixels: f32,
    /// Stable grass density from 0 to 1. Does not thin trees.
    pub density: f32,
    /// World-space field at this instant. The last displayed field is retained per view.
    pub wind: sashiko_environment::WindField,
}
impl Default for WorldView {
    fn default() -> Self {
        Self {
            visibility: Visibility::Frustum,
            detail_pixels: 12.,
            density: 1.,
            wind: Default::default(),
        }
    }
}

#[derive(Clone)]
pub struct WorldPrograms {
    init: ManagedProgram,
    patch: ManagedProgram,
    reset: ManagedProgram,
    cull: ManagedProgram,
    occlude: ManagedProgram,
    z: ManagedProgram,
    reduce: ManagedProgram,
    draw: ManagedRasterProgram,
    motion: Option<ManagedRasterProgram>,
}

#[cfg(test)]
mod tests;
