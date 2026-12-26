//! One admission pass per simulation update. Only its remaining upload
//! allowance can survive a presentation retry.
use super::*;
use crate::streaming::{AMBIENT, DRAW, FLOOR, MIB};
// Bounds for the owned tile payloads (not estimates of process RAM or VRAM).
// Height, lighting and virtual surface page. Foliage meshes are shared.
const WEIGHTS: usize = PAGE_SIDE as usize * PAGE_SIDE as usize * 8;
pub(super) const IO: u64 = (8 + DIFFUSE + SPECULAR + WEIGHTS) as u64;
const _: () = assert!(SHADOW_GRID_SIZE[0] <= 2601 * 2 && SHADOW_GRID_SIZE[1] <= 15000 * 2);
const GPU: u64 = (2601 * 2 * VERTEX_BYTES
    + 15000 * 2 * 4
    + SPECIAL_ARGUMENT_BYTES
    + WEIGHTS
    + DIFFUSE
    + SPECULAR) as u64;
// The existing 2 MiB host allowance covers the persistent prop list
// and another MiB of patch assembly scratch and landmark flowers.
pub(in crate::desktop::scene) const PLACEMENT_BYTES: usize = MIB as usize;
pub(super) const TILE: StreamCost = StreamCost {
    cpu_bytes: GPU + MIB + PLACEMENT_BYTES as u64,
    gpu_bytes: GPU,
    io_bytes: 0,
    upload_bytes: 0,
    cpu_micros: 0,
};
pub(super) const PATCH: StreamMemory = StreamMemory::new(TILE.cpu_bytes, TILE.gpu_bytes);
// Speculation must not crowd out the next foothold, current patch or ambience.
pub(super) const PREFETCH_MARGIN: StreamMemory = StreamMemory::new(
    FLOOR.cpu_bytes + PATCH.cpu_bytes + AMBIENT.cpu_bytes,
    PATCH.gpu_bytes,
);
const LIMITS: StreamCost = StreamCost {
    cpu_bytes: DRAW.cpu_bytes,
    gpu_bytes: DRAW.gpu_bytes,
    io_bytes: IO_SLOTS as u64 * IO,
    upload_bytes: MIB,
    cpu_micros: 1200,
};

pub(super) struct Admission {
    budget: StreamBudget,
    needs_current: bool,
    prefetch: bool,
}
impl Admission {
    pub(super) fn new(
        resident: usize,
        available: usize,
        uploading: bool,
        retiring: usize,
        needs_current: bool,
        pressure: u8,
    ) -> Result<Self> {
        // A cancelled I/O job keeps its credit until drained. An image
        // keeps its upload ticket. Allow at least one retiring version
        // even after the transfer queue empties.
        let mut budget = StreamBudget::new(LIMITS);
        let used = resident + (IO_SLOTS - available) + usize::from(uploading) + retiring.max(1);
        // The first debit on a fresh budget either fits or exceeds its limit.
        let _ = budget.admit(TILE, used as u64, Importance::Required)?;
        Ok(Self {
            budget,
            needs_current,
            prefetch: pressure.is_multiple_of(4),
        })
    }

    pub(super) fn request(&mut self, current: bool) -> Result<bool> {
        if !current && (self.needs_current || !self.prefetch) {
            return Ok(false);
        }
        let cost = StreamCost {
            io_bytes: IO,
            cpu_micros: if current { 350 } else { 650 },
            ..TILE
        };
        let importance = if current {
            Importance::Required
        } else {
            Importance::Deferrable
        };
        if self.budget.admit(cost, 1, importance)? != Outcome::Accepted {
            return Ok(false);
        }
        self.needs_current &= !current;
        Ok(true)
    }

    pub(super) fn into_upload_budget(self) -> UploadBudget {
        UploadBudget {
            bytes: self.budget.remaining().upload_bytes,
            submissions: 1,
        }
    }
}

// A presentation retry owns only the transfer that failed before submission.
// Accepted uploads and pending tickets resume on the next normal update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Work {
    Terrain,
    Flowers(Request),
}

pub(super) struct Turn {
    pub(super) work: Work,
    pub(super) budget: UploadBudget,
    blocked: bool,
}
impl Turn {
    pub(super) fn new(work: Work, budget: UploadBudget) -> Self {
        Self {
            work,
            budget,
            blocked: false,
        }
    }
    pub(super) fn texture_sent(&mut self, bytes: usize) {
        self.budget.bytes -= bytes as u64;
        self.budget.submissions -= 1;
    }
    pub(super) fn defer(&mut self, e: &AssetPrepareError) -> bool {
        self.blocked = e.capacity().is_some_and(|c| {
            matches!(
                c.recovery(),
                CapacityRecovery::Poll
                    | CapacityRecovery::ReleaseResults
                    | CapacityRecovery::ReleaseOwners
            )
        });
        self.blocked
    }
    pub(super) fn take_blocked(&mut self) -> bool {
        std::mem::take(&mut self.blocked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_jobs_and_retiring_tiles_still_cost_memory() {
        let budget = Admission::new(4, 0, true, 3, false, 0)
            .unwrap()
            .budget
            .remaining();
        assert_eq!(budget.cpu_bytes, LIMITS.cpu_bytes - 10 * TILE.cpu_bytes);
        assert_eq!(budget.gpu_bytes, LIMITS.gpu_bytes - 10 * TILE.gpu_bytes);
        assert_eq!(budget.upload_bytes, LIMITS.upload_bytes);
        let max_tiles = (LIMITS.cpu_bytes / TILE.cpu_bytes).min(LIMITS.gpu_bytes / TILE.gpu_bytes);
        assert!(Admission::new(1, IO_SLOTS, false, max_tiles as usize, false, 0).is_err());
    }

    #[test]
    fn current_cell_has_priority_and_pressure_throttles_only_prefetch() {
        let mut slow = Admission::new(0, 2, false, 0, true, 11).unwrap();
        assert!(!slow.request(false).unwrap());
        assert!(slow.request(true).unwrap());
        assert!(!slow.request(false).unwrap());
        let mut periodic = Admission::new(0, 2, false, 0, true, 8).unwrap();
        assert!(!periodic.request(false).unwrap());
        assert!(periodic.request(true).unwrap());
        assert!(periodic.request(false).unwrap());
        assert!(!periodic.request(false).unwrap());
        let mut ahead = Admission::new(1, 2, false, 0, false, 0).unwrap();
        assert!(ahead.request(false).unwrap());
        assert!(!ahead.request(false).unwrap()); // two speculative requests exceed 1.2 ms
    }

    #[test]
    fn current_patch_overruns_time_but_leaves_no_time_for_prefetch() {
        let mut admission = Admission::new(0, 2, false, 0, true, 0).unwrap();
        let spent = StreamCost {
            cpu_micros: 1000,
            ..Default::default()
        };
        assert_eq!(
            admission.budget.admit(spent, 1, Importance::Required),
            Ok(Outcome::Accepted)
        );
        assert!(admission.request(true).unwrap());
        assert_eq!(admission.budget.remaining().cpu_micros, 0);
        assert!(!admission.request(false).unwrap());
    }

    fn capacity(recovery: CapacityRecovery) -> AssetPrepareError {
        use sashiko_renderer_pbr::core::capacity::{RuntimeCapacityError, RuntimeCapacityKind};
        let cause: Box<dyn std::error::Error> = Box::new(RuntimeCapacityError::new(
            RuntimeCapacityKind::ExecutionSlots,
            recovery,
            Some(1),
            Some(2),
        ));
        cause.into()
    }

    #[test]
    fn retry_cannot_grant_another_transfer_after_acceptance() {
        let budget = UploadBudget {
            bytes: 4096,
            submissions: 1,
        };
        let mut slot = Pending::new(Importance::Deferrable);
        slot.replace(Turn::new(Work::Terrain, budget));
        for _ in 0..3 {
            let outcome = slot.poll::<()>(|turn| {
                assert!(turn.defer(&capacity(CapacityRecovery::Poll)));
                Ok(!turn.take_blocked())
            });
            assert_eq!(outcome, Ok(Some(Outcome::Deferred)));
        }
        let outcome = slot.poll::<()>(|turn| {
            assert_eq!(turn.work, Work::Terrain);
            assert_eq!(turn.budget.bytes, 4096);
            assert_eq!(turn.budget.submissions, 1);
            turn.texture_sent(3072);
            assert_eq!(turn.budget.bytes, 1024);
            assert_eq!(turn.budget.submissions, 0);
            Ok(!turn.take_blocked())
        });
        assert_eq!(outcome, Ok(Some(Outcome::Accepted)));
        assert_eq!(slot.poll::<()>(|_| panic!("duplicate upload")), Ok(None));
        let mut failed = Turn::new(Work::Terrain, budget);
        assert!(!failed.defer(&capacity(CapacityRecovery::Reconfigure)));
        assert!(!failed.take_blocked());
    }
}
