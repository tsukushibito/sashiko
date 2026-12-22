//! Placement inspection belongs to the cooker, never to a draw or a sweep.
use super::*;
use sashiko_terrain::{BedrockMap, RockKind, RockPose, TerrainSnapshot};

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
        Self::for_kind(bed, strata, shape, pose, RockKind::Wall)
    }

    /// Only explicitly placed, decorative pebbles may reach the wash line.
    /// Never relax the road, project protection, or deep-water masks.
    pub fn for_kind(
        bed: &TerrainSnapshot,
        strata: &BedrockMap,
        shape: &RockMesh,
        pose: RockPose,
        kind: RockKind,
    ) -> Self {
        let pebble = kind == RockKind::Scree
            && pose.size.to_array().iter().all(|s| *s <= 0.5)
            && pose.size.y() <= 0.31;
        let mut report = Self {
            min_m: f32::INFINITY,
            max_m: f32::NEG_INFINITY,
            ..Self::default()
        };
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        // A nearest mask can address the dry corner of a partly wet
        // triangle. Use the exact hydrographic face for the channel limit.
        let protected = |xz, depth: f32| {
            strata.nearest(xz).is_none_or(|s| {
                s.road > 0.18 || s.protection > 0.05 || (!pebble && s.bank > 0.48) || depth > 0.035
            })
        };
        let blocked = |xz| {
            bed.bed_and_depth(xz)
                .is_none_or(|(_, depth)| protected(xz, depth))
        };
        report.blocked = blocked([pose.center.x(), pose.center.z()]);
        for &local in &shape.positions {
            let p = pose.point(local);
            let xz = [p.x(), p.z()];
            let Some((y, depth)) = bed.bed_and_depth(xz) else {
                report.blocked = true;
                continue;
            };
            let gap = p.y() - y;
            report.embedded += usize::from(gap < -0.001);
            report.exposed += usize::from(gap > 0.001);
            report.min_m = report.min_m.min(gap);
            report.max_m = report.max_m.max(gap);
            report.blocked |= protected(xz, depth);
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
            report.blocked = (z0..=z1).any(|j| (x0..=x1).any(|i| blocked(grid.world([i, j]))));
        }
        report
    }

    pub fn grounded(&self) -> bool {
        let total = self.embedded + self.exposed;
        !self.blocked && self.embedded >= 3.max(total / 40) && self.exposed >= 3.max(total / 15)
    }
}
