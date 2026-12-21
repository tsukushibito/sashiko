//! Opt-in feedback inspection. Decode into storage owned by the caller.
//! Inspect a live table or the bounded state retained with a submitted view.
use super::*;
use crate::vt::PageUse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugView {
    RequestedMip,
    SuppliedMip,
    Fallback,
    Residency,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    pub requested: u64,
    pub exact: u64,
    pub root_fallback: u64,
    pub in_flight: u64,
    pub dirty: u64,
    pub demand: [u64; 32],
    pub supplied: [u64; 32],
}

impl Coverage {
    /// Fraction of the textured samples supplied at the requested resolution.
    /// Empty/background feedback never contributes to that fraction.
    pub fn exact_ratio(self) -> Option<f64> {
        (self.requested != 0).then(|| self.exact as f64 / self.requested as f64)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheUsage {
    pub resident: usize,
    pub slots: usize,
    pub dropped_votes: u64,
    pub resident_bytes: u64,
    pub resident_limit: u64,
    pub transfer_limit: u64,
    pub pending_reads: usize,
    pub waiting_for_copy: usize,
}

struct Sample {
    requested: PageKey,
    supplied: PageKey,
    state: PageUse,
    root: bool,
}

const EXACT: [u8; 3] = [42, 198, 157];
const COARSER: [u8; 3] = [252, 182, 62];
const ROOT: [u8; 3] = [232, 70, 91];
const PENDING: [u8; 3] = [51, 158, 249];
const STALE: [u8; 3] = [195, 132, 248];
fn level(mip: u8) -> [u8; 3] {
    // Categorical colors for adjacent mip levels, finest to coarsest.
    const COLORS: [[u8; 3]; 17] = [
        [68, 214, 241],
        [54, 121, 234],
        [121, 90, 235],
        [202, 90, 241],
        [235, 87, 148],
        [255, 121, 65],
        [244, 202, 67],
        [163, 213, 73],
        [55, 196, 129],
        [27, 139, 138],
        [18, 83, 135],
        [76, 60, 147],
        [142, 54, 118],
        [158, 77, 69],
        [126, 114, 61],
        [96, 129, 89],
        [226, 224, 186],
    ];
    COLORS[usize::from(mip)]
}

impl Sample {
    fn color(&self, view: DebugView) -> [u8; 3] {
        match view {
            DebugView::RequestedMip => level(self.requested.mip),
            DebugView::SuppliedMip => level(self.supplied.mip),
            DebugView::Fallback if self.requested == self.supplied => EXACT,
            DebugView::Fallback if self.root => ROOT,
            DebugView::Fallback => COARSER,
            DebugView::Residency => match self.state {
                PageUse::Resident(_) => EXACT,
                PageUse::Reading | PageUse::Transferring => PENDING,
                PageUse::Dirty(_) => STALE,
                PageUse::Missing => ROOT,
            },
        }
    }
    fn count(&self, report: &mut Coverage) {
        report.requested += 1;
        report.exact += u64::from(self.requested == self.supplied);
        report.root_fallback += u64::from(self.root && self.requested != self.supplied);
        report.in_flight += u64::from(matches!(
            self.state,
            PageUse::Reading | PageUse::Transferring
        ));
        report.dirty += u64::from(matches!(self.state, PageUse::Dirty(_)));
        report.demand[usize::from(self.requested.mip)] += 1;
        report.supplied[usize::from(self.supplied.mip)] += 1;
    }
}

/// Optional per-in-flight-view storage. A readback arriving after another
/// transfer must be attributed to the mappings available at draw time.
pub struct FeedbackState {
    plan: u64,
    active: std::collections::HashMap<(usize, PageKey), (PageUse, bool)>,
    stats: StreamStats,
    usage: CacheUsage,
}
impl FeedbackState {
    pub fn stats(&self) -> StreamStats {
        self.stats
    }
    pub fn usage(&self) -> CacheUsage {
        self.usage
    }
}
impl VirtualTextures {
    /// Allocate at preparation time, once per in-flight diagnostic view.
    pub fn feedback_state(&self) -> FeedbackState {
        let usage = self.usage();
        let mut state = FeedbackState {
            plan: self.plan,
            active: std::collections::HashMap::with_capacity(2 * usage.slots),
            stats: self.stats,
            usage,
        };
        self.save_feedback_state(&mut state).expect("same plan");
        state
    }
    pub fn save_feedback_state(&self, state: &mut FeedbackState) -> io::Result<()> {
        if self.plan != state.plan {
            return Err(invalid("VT feedback state belongs to another plan"));
        }
        state.active.clear();
        state.stats = self.stats;
        state.usage = self.usage();
        for pool in &self.pools {
            pool.table.visit_active(|i, key, status, published| {
                state
                    .active
                    .insert((pool.first + i, key), (status, published));
            });
        }
        Ok(())
    }

    pub fn usage(&self) -> CacheUsage {
        CacheUsage {
            resident: self.pools.iter().map(|pool| pool.table.occupancy()).sum(),
            slots: self.pools.iter().map(|pool| pool.table.capacity()).sum(),
            dropped_votes: self
                .pools
                .iter()
                .map(|pool| pool.table.dropped_votes())
                .fold(0u64, u64::saturating_add),
            resident_bytes: self.stats.resident_bytes,
            resident_limit: self.resident_limit,
            transfer_limit: self.budget,
            pending_reads: self.capacity - self.free.len() - self.ready.len(),
            waiting_for_copy: self.ready.len(),
        }
    }

    /// Analyze a packed feedback image from this plan. Optional output is
    /// top-down RGBA8 with transparent background. No allocations or GPU work.
    pub fn inspect(
        &self,
        pixels: &[u8],
        overlay: Option<(DebugView, &mut [u8])>,
    ) -> io::Result<Coverage> {
        self.inspect_at(None, pixels, overlay)
    }
    /// Pass the snapshot associated with the submitted view for pipelined
    /// readback. Without one, inspect the current physical cache.
    pub fn inspect_at(
        &self,
        saved: Option<&FeedbackState>,
        pixels: &[u8],
        mut overlay: Option<(DebugView, &mut [u8])>,
    ) -> io::Result<Coverage> {
        if saved.is_some_and(|s| s.plan != self.plan) {
            return Err(invalid("mismatched VT plan"));
        }
        if !pixels.len().is_multiple_of(FeedbackSample::BYTES)
            || overlay
                .as_ref()
                .is_some_and(|(_, dst)| dst.len() != pixels.len() / FeedbackSample::BYTES * 4)
        {
            return Err(invalid("VT feedback or overlay extent mismatch"));
        }
        let mut report = Coverage::default();
        for (i, &pixel) in pixels
            .as_chunks::<{ FeedbackSample::BYTES }>()
            .0
            .iter()
            .enumerate()
        {
            let color = if let Some(sample) = FeedbackSample::decode(pixel) {
                let (id, requested) = self
                    .address(sample)
                    .ok_or_else(|| invalid("invalid VT feedback address"))?;
                let table = self.table(id)?;
                let root = table.layout().root();
                let (supplied, state) = if let Some(snapshot) = saved {
                    let get = |key| {
                        snapshot
                            .active
                            .get(&(id.index, key))
                            .copied()
                            .unwrap_or((PageUse::Missing, false))
                    };
                    let (status, available) = get(requested);
                    let mut page = requested;
                    let mut hit = available;
                    while !hit {
                        if page == root {
                            return Err(invalid("missing saved VT root"));
                        }
                        page = page.parent().unwrap();
                        hit = get(page).1;
                    }
                    (page, status)
                } else {
                    (
                        table
                            .lookup(requested)
                            .ok_or_else(|| invalid("VT root not resident"))?
                            .0,
                        table.status(requested)?,
                    )
                };
                let sample = Sample {
                    requested,
                    supplied,
                    state,
                    root: supplied == root,
                };
                sample.count(&mut report);
                overlay.as_ref().map(|(view, _)| {
                    let [r, g, b] = sample.color(*view);
                    [r, g, b, 255]
                })
            } else {
                None
            };
            if let Some((_, dst)) = overlay.as_mut() {
                dst[i * 4..i * 4 + 4].copy_from_slice(&color.unwrap_or_default());
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn largest_root_is_visible_in_the_debug_palette() {
        assert_ne!(level(15), level(16));
    }
}
