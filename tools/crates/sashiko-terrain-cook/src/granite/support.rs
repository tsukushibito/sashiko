//! Placement inspection belongs to the cooker, never to a draw or a sweep.
use super::*;
use sashiko_terrain::{BedrockMap, RockPose, TerrainSnapshot};

#[derive(Clone, Copy, Debug, Default)]
pub struct RockSupport {
    pub embedded: usize,
    pub exposed: usize,
    pub blocked: bool,
    pub min_m: f32,
    pub max_m: f32,
}

impl RockSupport {
    /// Inspect the collision hull against the same pre-detail bed and masks
    /// used for automatic placement. Insets protect a route through the centre
    /// of a large slab even if none of its corners falls on the road.
    pub fn inspect(
        bed: &TerrainSnapshot,
        strata: &BedrockMap,
        shape: &RockMesh,
        pose: RockPose,
    ) -> Self {
        let mut report = Self {
            min_m: f32::INFINITY,
            max_m: f32::NEG_INFINITY,
            ..Self::default()
        };
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        let protected = |xz| {
            strata
                .nearest(xz)
                .is_none_or(|s| s.road > 0.18 || s.bank > 0.48 || s.protection > 0.05)
        };
        for &local in &shape.positions {
            let p = pose.point(local);
            let xz = [p.x(), p.z()];
            let Some(y) = bed.height(xz) else {
                report.blocked = true;
                continue;
            };
            let gap = p.y() - y;
            report.embedded += usize::from(gap < -0.001);
            report.exposed += usize::from(gap > 0.001);
            report.min_m = report.min_m.min(gap);
            report.max_m = report.max_m.max(gap);
            report.blocked |= protected(xz);
            for axis in 0..2 {
                lo[axis] = lo[axis].min(xz[axis]);
                hi[axis] = hi[axis].max(xz[axis]);
            }
        }
        // Conservative projection. Reject overhangs across the reserved
        // corridor too, including narrow spans between shell vertices.
        if !report.blocked && !shape.positions.is_empty() {
            let grid = bed.grid();
            let [x0, z0] = grid.lattice(lo).map(|v| v.ceil() as usize);
            let [x1, z1] = grid.lattice(hi).map(|v| v.floor() as usize);
            report.blocked = (z0..=z1).any(|j| (x0..=x1).any(|i| protected(grid.world([i, j]))));
        }
        report
    }

    pub fn grounded(&self) -> bool {
        let total = self.embedded + self.exposed;
        !self.blocked && self.embedded >= 3.max(total / 40) && self.exposed >= 3.max(total / 15)
    }
}
