//! Plan the active world once, at bake and import. A patch owns one copy
//! of each part. A crossfade may submit both LODs to the renderer.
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
    pub parts: usize,
    draws: usize,
}

impl Cell {
    fn add(&mut self, prop: Prop) {
        self.props += 1;
        let (parts, levels) = match prop {
            Prop::Tree | Prop::Fir => (2, 2),
            Prop::Boulder => (1, 2),
            Prop::Bush => (3, 1),
        };
        self.parts += parts;
        self.draws += parts * levels;
        self.colliders += usize::from(prop != Prop::Bush);
    }

    fn storage(self) -> usize {
        self.props * size_of::<Scenery>() + self.colliders * size_of::<BodyId>()
    }
}

/// The two versions of a review share one pool but are never drawn together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Population {
    /// All resident cells, including overlapping LODs.
    pub prop_draws: usize,
    /// Each of these is a maximum for a single streamed patch.
    pub parts: usize,
    pub grass: usize,
    pub flowers: usize,
}

impl Population {
    pub fn union(self, other: Self) -> Self {
        Self {
            prop_draws: self.prop_draws.max(other.prop_draws),
            parts: self.parts.max(other.parts),
            grass: self.grass.max(other.grass),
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
                matches!(rule.asset.as_str(), "grass" | "flowers")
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

        let mut cells = [Cell::default(); 25];
        let mut peak = Population::default();
        for (i, load) in cells.iter_mut().enumerate() {
            let cell = [(i % 5) as u16, (i / 5) as u16];
            let (mut grass, mut flowers) = (0, 0);
            for g in map.generated(cell) {
                if !(0.1..=MAX_SCALE).contains(&g.scale) {
                    return Err(io::Error::other("valley scatter scale outside 0.1..4"));
                }
                match map.rules()[g.rule as usize].asset.as_str() {
                    "grass" => grass += 1,
                    "flowers" => flowers += 1,
                    asset => load.add(Prop::from_asset(asset).expect("resolved scatter rule")),
                }
            }
            if grass > TUFTS || flowers > CLUSTERS {
                return Err(io::Error::other(format!(
                    "scatter capacity exceeded in {cell:?}: grass {grass}/{TUFTS}, flowers {flowers}/{CLUSTERS}"
                )));
            }
            if load.storage() > SCENERY_BYTES {
                return Err(io::Error::other(format!(
                    "scenery in {cell:?} needs {} bytes of collision storage, available {SCENERY_BYTES}",
                    load.storage()
                )));
            }
            peak.parts = peak.parts.max(load.parts);
            peak.grass = peak.grass.max(grass);
            peak.flowers = peak.flowers.max(flowers);
        }
        peak.prop_draws = resident_peak(cells.map(|v| v.draws));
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
