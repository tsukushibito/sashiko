//! Keep the charge after unpublishing, through both upload completion and
//! the last accepted draw that may reference the asset. Later draws never
//! extend the wait. Presentation only uses the finished frame image.
use super::*;
use echoes_of_the_valley::streaming::DRAW;

struct Pending {
    last_draw: Option<FrameId>,
    _lease: Lease,
}

impl Pending {
    fn new(lease: Lease, renderer: &WindowRenderer) -> Self {
        lease.stage(Stage::Retiring);
        Self {
            last_draw: renderer.pending_draws().next_back(),
            _lease: lease,
        }
    }

    fn in_flight(&self, renderer: &WindowRenderer) -> bool {
        self.last_draw
            .is_some_and(|id| renderer.pending_draws().any(|draw| draw == id))
    }
}

pub(super) struct Retirements {
    patches: Vec<Pending>,
    flowers: Option<Pending>,
}

impl Retirements {
    pub(super) fn new() -> Self {
        // Admission counts active and retiring patches against this same bound.
        Self {
            patches: Vec::with_capacity((DRAW.cpu_bytes / budget::PATCH.cpu_bytes) as usize),
            flowers: None,
        }
    }
    pub(super) fn patch_count(&self) -> usize {
        self.patches.len()
    }
    pub(super) fn holds_flowers(&self) -> bool {
        self.flowers.is_some()
    }
    pub(super) fn patch(&mut self, lease: Lease, renderer: &WindowRenderer) {
        assert!(self.patches.len() < self.patches.capacity());
        self.patches.push(Pending::new(lease, renderer));
    }
    pub(super) fn flowers(&mut self, lease: Lease, renderer: &WindowRenderer) {
        assert!(self.flowers.is_none());
        self.flowers = Some(Pending::new(lease, renderer));
    }

    /// While cancelled transfers still own results, do not start another one.
    /// Pending draws alone need not block unrelated work.
    pub(super) fn collect(
        &mut self,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<bool> {
        if self.patches.is_empty() && self.flowers.is_none() {
            return Ok(true);
        }
        if renderer.collect_assets(&mut lib.meshes, &mut lib.materials)? != 0 {
            return Ok(false);
        }
        self.patches.retain(|p| p.in_flight(renderer));
        if self
            .flowers
            .as_ref()
            .is_some_and(|p| !p.in_flight(renderer))
        {
            self.flowers = None;
        }
        Ok(true)
    }
}
