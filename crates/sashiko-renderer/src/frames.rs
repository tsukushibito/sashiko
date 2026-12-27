//! Bounded, host-owned Graph submissions. The runtime can also be servicing
//! other views and transfers. Only consume the results this host accepted.

use crate::core::runtime::{ExecutionError, FrameCompletion, FrameId, FrameSubmission, Runtime};
use std::{
    collections::{TryReserveError, VecDeque},
    num::NonZeroUsize,
    time::Duration,
};

#[cfg(all(feature = "webgpu", target_arch = "wasm32", target_os = "unknown"))]
pub mod browser;

/// In-order retirement of one stream of draws on a single runtime.
///
/// Use the same limit as the scene's preparation. A pending draw occupies
/// one slot until its completion is observed, even after the host hands
/// its image to a presenter. Presentation and transfers have their own lifetimes.
/// Keep this owner until empty and do not also poll these IDs elsewhere.
pub struct FramesInFlight<T = ()> {
    limit: NonZeroUsize,
    pending: VecDeque<(FrameId, T)>,
}

impl<T> FramesInFlight<T> {
    pub fn new(limit: NonZeroUsize) -> Result<Self, TryReserveError> {
        let mut pending = VecDeque::new();
        pending.try_reserve_exact(limit.get())?;
        Ok(Self { limit, pending })
    }

    pub fn limit(&self) -> usize {
        self.limit.get()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Accepted draws in submission order, without polling.
    pub fn pending(&self) -> impl DoubleEndedIterator<Item = FrameId> + ExactSizeIterator + '_ {
        self.pending.iter().map(|(id, _)| *id)
    }

    /// Check capacity before acquiring a drawable or building the Graph.
    /// Dropping the slot before submission leaves the queue unchanged.
    pub fn try_reserve(&mut self) -> Option<FrameSlot<'_, T>> {
        (self.pending.len() < self.limit()).then_some(FrameSlot(&mut self.pending))
    }

    /// Retire only the oldest draw. None means empty or still pending.
    /// Use zero for a nonblocking poll (required on the browser).
    pub fn wait_next(
        &mut self,
        runtime: &mut Runtime,
        timeout: Duration,
    ) -> Result<Option<(FrameCompletion, T)>, ExecutionError> {
        let Some(&(id, _)) = self.pending.front() else {
            return Ok(None);
        };
        let Some(done) = runtime.wait_for_frame(id, timeout)? else {
            return Ok(None);
        };
        Ok(Some(self.retire(done)))
    }

    fn retire(&mut self, done: FrameCompletion) -> (FrameCompletion, T) {
        let (id, data) = self.pending.pop_front().expect("observed pending frame");
        debug_assert_eq!(id, done.id());
        (done, data)
    }
}

/// Exclusive reservation for one submission. This does not borrow the runtime.
#[must_use]
pub struct FrameSlot<'a, T>(&'a mut VecDeque<(FrameId, T)>);

impl<T> FrameSlot<'_, T> {
    /// Track a newly accepted draw exactly once, before fallible post-submit
    /// work. The receipt remains available for publication or presentation.
    pub fn accept(self, receipt: &FrameSubmission, data: T) {
        self.0.push_back((receipt.id(), data));
    }
}
