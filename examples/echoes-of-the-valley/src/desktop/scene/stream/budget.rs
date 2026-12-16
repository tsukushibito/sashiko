//! One admission pass per simulation update. Only its remaining upload
//! allowance can survive a presentation retry.
use super::*;
use crate::streaming::{AMBIENT, DRAW, FLOOR, MIB};
// Bounds for the owned tile payloads (not estimates of process RAM or VRAM).
// Images, generated geometry and a material are all charged before I/O.
const WEIGHTS: usize = PAGE_SIDE as usize * PAGE_SIDE as usize * 8;
pub(super) const IO: u64 = (8 * 2 + ALBEDO + 4 + DIFFUSE + SPECULAR + WEIGHTS) as u64;
// Admission remains conservative for every valid world. The actual device
// reservation is specialized once to the loaded pair of world revisions.
const PLANTS: [[usize; 2]; 3] = plant_sizes(world::Population {
    props: 0,
    prop_draws: 0, // only grass and flower meshes use the tile pool
    grass: world::TUFTS,
    flowers: world::CLUSTERS,
});
const _: () = assert!(SHADOW_GRID_SIZE[0] <= 2601 * 2 && SHADOW_GRID_SIZE[1] <= 15000 * 2);
const GPU: u64 = ((2601 * 2 + PLANTS[0][0] + PLANTS[1][0] + PLANTS[2][0]) * VERTEX_BYTES
    + (15000 * 2 + PLANTS[0][1] + PLANTS[1][1] + PLANTS[2][1]) * 4
    + MATERIAL_BYTES * 2
    + WEIGHTS
    + ALBEDO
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
        if !budget.admit(TILE, used as u64) {
            return Err("resident terrain exceeds configured budget".into());
        }
        Ok(Self {
            budget,
            needs_current,
            prefetch: pressure.is_multiple_of(4),
        })
    }

    pub(super) fn request(&mut self, current: bool) -> bool {
        if !current && (self.needs_current || !self.prefetch) {
            return false;
        }
        let cost = StreamCost {
            io_bytes: IO,
            cpu_micros: if current { 350 } else { 650 },
            ..TILE
        };
        if !self.budget.admit(cost, 1) {
            return false;
        }
        self.needs_current &= !current;
        true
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
    pub(super) fn retry(self) -> Option<Self> {
        self.blocked.then(|| Self::new(self.work, self.budget))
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
        assert!(Admission::new(4, 0, true, 9, false, 0).is_err());
    }

    #[test]
    fn current_cell_has_priority_and_pressure_throttles_only_prefetch() {
        let mut slow = Admission::new(0, 2, false, 0, true, 11).unwrap();
        assert!(!slow.request(false));
        assert!(slow.request(true));
        assert!(!slow.request(false));
        let mut periodic = Admission::new(0, 2, false, 0, true, 8).unwrap();
        assert!(!periodic.request(false));
        assert!(periodic.request(true));
        assert!(periodic.request(false));
        assert!(!periodic.request(false));
        let mut ahead = Admission::new(1, 2, false, 0, false, 0).unwrap();
        assert!(ahead.request(false));
        assert!(!ahead.request(false)); // two speculative requests exceed 1.2 ms
    }

    fn capacity(recovery: CapacityRecovery) -> AssetPrepareError {
        use sashiko_renderer::core::capacity::{RuntimeCapacityError, RuntimeCapacityKind};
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
        let mut turn = Turn::new(Work::Terrain, budget);
        for _ in 0..3 {
            assert!(turn.defer(&capacity(CapacityRecovery::Poll)));
            turn = turn.retry().unwrap();
            assert_eq!(turn.work, Work::Terrain);
            assert_eq!(turn.budget.bytes, 4096);
            assert_eq!(turn.budget.submissions, 1);
        }
        turn.texture_sent(3072);
        assert_eq!(turn.budget.bytes, 1024);
        assert_eq!(turn.budget.submissions, 0);
        assert!(turn.retry().is_none());
        let mut failed = Turn::new(Work::Terrain, budget);
        assert!(!failed.defer(&capacity(CapacityRecovery::Reconfigure)));
        assert!(failed.retry().is_none());
    }
}
