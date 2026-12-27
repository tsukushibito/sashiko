//! Nonblocking Canvas draws. A host may mix pipelines, but every draw in
//! one stream uses the same runtime and has no CPU readback. Capture uses
//! a separate submission after [FramesInFlight::drain_canvas].

use super::{FrameSlot, FramesInFlight};
use crate::{
    PipelineResult,
    core::{
        graph::CompiledGraph,
        runtime::{ExecutionError, FrameSubmission, Runtime},
        webgpu::{CanvasFrame, CanvasTarget},
    },
};
use std::{num::NonZeroUsize, time::Duration};

/// Allow the previous draw to finish during the next browser turn. Use this
/// value for preparation or choose a smaller limit on memory-constrained hosts.
pub const DEFAULT_CANVAS_FRAMES: NonZeroUsize = NonZeroUsize::new(2).unwrap();

/// Scene resources associated with one stream of Canvas draws.
pub trait CanvasScene {
    fn runtime(&mut self) -> &mut Runtime;

    /// Called after each completed draw releases its CPU result. Collect any
    /// scene-specific resources here as well as the runtime's released images.
    fn collect(&mut self) -> PipelineResult<()> {
        self.runtime().collect_released_images()?;
        Ok(())
    }
}

impl CanvasScene for Runtime {
    fn runtime(&mut self) -> &mut Runtime {
        self
    }
}

impl FramesInFlight {
    /// Reclaim completed draws, without waiting or consuming unrelated results.
    /// The returned borrow can be used to draw once, or just check for idle.
    pub fn poll_canvas(
        &mut self,
        scene: &mut impl CanvasScene,
    ) -> PipelineResult<CanvasStatus<'_>> {
        while let Some((done, ())) = self.wait_next(scene.runtime(), Duration::ZERO)? {
            drop(done);
            scene.collect()?;
        }
        Ok(CanvasStatus(self))
    }

    /// Before resizing, capturing or closing, yield to the browser until all
    /// accepted draws retire. Cancellation leaves unobserved IDs in the queue.
    pub async fn drain_canvas(&mut self, scene: &mut impl CanvasScene) -> PipelineResult<()> {
        while let Some(&(id, ())) = self.pending.front() {
            let done = scene.runtime().wait_for_webgpu_frame(id).await?;
            drop(self.retire(done));
            scene.collect()?;
        }
        Ok(())
    }
}

/// The stream after a nonblocking poll. A busy stream can still have a free slot.
pub struct CanvasStatus<'a>(&'a mut FramesInFlight);

impl<'a> CanvasStatus<'a> {
    pub fn is_idle(&self) -> bool {
        self.0.is_empty()
    }

    /// None means retry the latest state on a later browser turn. In particular,
    /// do not acquire a surface or build a Graph while all slots are occupied.
    pub fn begin(
        self,
        target: &'a mut CanvasTarget,
    ) -> PipelineResult<Option<CanvasSubmission<'a>>> {
        let Some(slot) = self.0.try_reserve() else {
            return Ok(None);
        };
        Ok(target
            .begin_frame()?
            .map(|canvas| CanvasSubmission { slot, canvas }))
    }
}

/// A reserved draw and its drawable. Submit synchronously, before returning
/// to the browser. Dropping this token without submitting frees the slot.
#[must_use]
pub struct CanvasSubmission<'a> {
    slot: FrameSlot<'a, ()>,
    canvas: CanvasFrame<'a>,
}

impl CanvasSubmission<'_> {
    /// Track the ID before returning the receipt for publication. A later
    /// publication error cannot lose an already accepted draw.
    pub fn submit(
        self,
        runtime: &mut Runtime,
        plan: &CompiledGraph,
    ) -> Result<FrameSubmission, ExecutionError> {
        let receipt = runtime.submit_to_canvas(plan, self.canvas)?;
        self.slot.accept(&receipt, ());
        Ok(receipt)
    }
}
