//! Plan the active world once, at bake and import. A patch owns one instance
//! per prop. A crossfade may submit both LODs to the renderer.
use super::{CLUSTERS, MATERIALS, TUFTS};
use crate::{
    streaming::{CELLS, SCENERY_BYTES},
    valley::{Prop, Scenery},
};
use sashiko::{asset::world::BiomeMap, physics::BodyId};
use std::io;

pub(crate) const MAX_SCALE: f32 = 4.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cell {
    pub props: usize,
    pub colliders: usize,
    draws: usize,
    trees: usize,
}

impl Cell {
    fn add(&mut self, prop: Prop) {
        self.props += 1;
        self.draws += match prop {
            // The forest owns every tree draw. Physics still needs the
            // original props and colliders when the local patch is active.
            Prop::Tree | Prop::Fir => {
                self.trees += 1;
                0
            }
            Prop::Boulder => 2,
            Prop::Bush => 3,
            Prop::Fern => 2, // hand-placed with an opaque proxy
        };
        self.colliders += usize::from(prop.collides());
    }

    fn storage(self) -> usize {
        self.props * size_of::<Scenery>() + self.colliders * size_of::<BodyId>()
    }
}

/// The two versions of a review share one pool but are never drawn together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Population {
    /// Non-tree draws in resident cells, including overlapping LODs.
    pub prop_draws: usize,
    /// Scattered trees across the complete forest.
    pub forest_trees: usize,
    /// Non-tree instances per streamed render patch.
    pub patch_props: usize,
    /// Each of these is a maximum for a single streamed patch.
    pub props: usize,
    pub understory: usize,
    pub flowers: usize,
}

impl Population {
    pub fn union(self, other: Self) -> Self {
        Self {
            prop_draws: self.prop_draws.max(other.prop_draws),
            forest_trees: self.forest_trees.max(other.forest_trees),
            patch_props: self.patch_props.max(other.patch_props),
            props: self.props.max(other.props),
            understory: self.understory.max(other.understory),
            flowers: self.flowers.max(other.flowers),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Census {
    pub cells: [Cell; 25],
    pub peak: Population,
    pub colliders: usize,
}

impl Census {
    pub(crate) fn measure(map: &BiomeMap) -> io::Result<Self> {
        if map.materials() != MATERIALS {
            return Err(io::Error::other(
                "terrain palette does not match the valley",
            ));
        }
        for rule in map.rules() {
            let supported = if rule.ground_cover {
                matches!(rule.asset.as_str(), "grass" | "flowers" | "fern" | "sasa")
            } else {
                Prop::from_asset(&rule.asset).is_some()
            };
            if !supported {
                return Err(io::Error::other(format!(
                    "unsupported valley scatter asset for {}",
                    rule.id
                )));
            }
        }

        let mut cover = CoverWindow::new();
        let mut cells = [Cell::default(); 25];
        let mut peak = Population::default();
        for (i, load) in cells.iter_mut().enumerate() {
            let cell = [(i % 5) as u16, (i / 5) as u16];
            let (mut understory, mut flowers) = (0, 0);
            for g in map.generated(cell) {
                if !(0.1..=MAX_SCALE).contains(&g.scale) {
                    return Err(io::Error::other("valley scatter scale outside 0.1..4"));
                }
                let rule = &map.rules()[g.rule as usize];
                let asset = rule.asset.as_str();
                if rule.ground_cover {
                    cover.add(g.xz, matches!(asset, "sasa" | "fern"));
                    if asset == "flowers" {
                        flowers += 1;
                    } else {
                        understory += 1;
                    }
                } else {
                    load.add(Prop::from_asset(asset).expect("resolved scatter rule"));
                }
            }
            if understory > TUFTS || flowers > CLUSTERS {
                return Err(io::Error::other(format!(
                    "scatter capacity exceeded in {cell:?}: understory {understory}/{TUFTS}, flowers {flowers}/{CLUSTERS}"
                )));
            }
            if load.storage() > SCENERY_BYTES {
                return Err(io::Error::other(format!(
                    "scenery in {cell:?} needs {} bytes of collision storage, available {SCENERY_BYTES}",
                    load.storage()
                )));
            }
            peak.props = peak.props.max(load.props);
            peak.patch_props = peak.patch_props.max(load.props - load.trees);
            peak.forest_trees += load.trees;
            peak.understory = peak.understory.max(understory);
            peak.flowers = peak.flowers.max(flowers);
        }
        peak.prop_draws = resident_peak(cells.map(|v| v.draws)) + cover.peak();
        Ok(Self {
            colliders: resident_peak(cells.map(|v| v.colliders)),
            cells,
            peak,
        })
    }
}

// Also covers a partially loaded neighbourhood, in any publication order.
// Reserving nine copies of the densest cell wastes space in isolated groves.
fn resident_peak(mut counts: [usize; 25]) -> usize {
    counts.sort_unstable();
    counts.into_iter().rev().take(CELLS).sum()
}

// An axis-aligned square enclosing the horizontal fade radius of every possible
// camera position. Counts include the entire map, regardless of publication order,
// light, frustum, LOD or authoring overrides. No per-frame allocation or truncation.
struct CoverWindow {
    bins: Vec<[usize; 2]>,
}
impl CoverWindow {
    const STEP: usize = 5;
    const SIDE: usize = (super::REGIONS as usize * super::REGION_M as usize).div_ceil(Self::STEP);
    fn new() -> Self {
        Self {
            bins: vec![[0; 2]; Self::SIDE * Self::SIDE],
        }
    }
    fn add(&mut self, xz: [f32; 2], shadow: bool) {
        let [x, z] = xz.map(|v| {
            ((v.floor() as i32 + super::HALF_M).max(0) as usize / Self::STEP).min(Self::SIDE - 1)
        });
        let bin = &mut self.bins[z * Self::SIDE + x];
        bin[0] += 2; // adjacent LODs
        bin[1] += usize::from(shadow);
    }
    fn peak(self) -> usize {
        let mut sums = vec![[0; 2]; (Self::SIDE + 1) * (Self::SIDE + 1)];
        let at = |x, z| z * (Self::SIDE + 1) + x;
        let mut peak = [0; 2];
        let extent = [super::HERB_RANGE, super::HERB_SHADOW_RANGE]
            .map(|r| (2. * r / Self::STEP as f32).ceil() as usize + 1);
        for z in 1..=Self::SIDE {
            for x in 1..=Self::SIDE {
                let cell = self.bins[(z - 1) * Self::SIDE + x - 1];
                for i in 0..2 {
                    let sum = cell[i] + sums[at(x - 1, z)][i] + sums[at(x, z - 1)][i]
                        - sums[at(x - 1, z - 1)][i];
                    sums[at(x, z)][i] = sum;
                    let (a, b) = (x.saturating_sub(extent[i]), z.saturating_sub(extent[i]));
                    let count = sum + sums[at(a, b)][i] - sums[at(x, b)][i] - sums[at(a, z)][i];
                    peak[i] = peak[i].max(count);
                }
            }
        }
        peak[0] + peak[1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cover_window_covers_edges_overlapping_lods_and_shadow_proxies() {
        let mut cover = CoverWindow::new();
        for x in [-249.99, -225., -202.01, -140.01, 249.99] {
            cover.add([x, -249.99], true);
        }
        assert_eq!(cover.peak(), 4 * 2 + 3);
    }
}
