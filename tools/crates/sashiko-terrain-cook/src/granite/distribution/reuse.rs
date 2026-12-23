//! Only the previous result is indexed while committing an edit. Missing
//! groups also cache a decision (a candidate did not pass the siting tests).
use super::{RockInstance, RockLibrary, RockRecipe, TerrainGrid, feature};
use crate::{TerrainCook, edit::Path};
use sashiko_terrain::TerrainChangeSet;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlacementWork {
    /// Candidate groups, including those rejected before placement.
    pub evaluated: usize,
    pub reused: usize,
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: [f32; 2],
    hi: [f32; 2],
}

impl Bounds {
    fn around(p: [f32; 2], radius: f32) -> Self {
        Self {
            lo: p.map(|v| v - radius),
            hi: p.map(|v| v + radius),
        }
    }
    fn expanded(self, radius: f32) -> Self {
        Self {
            lo: self.lo.map(|v| v - radius),
            hi: self.hi.map(|v| v + radius),
        }
    }
    fn overlaps(self, other: Self) -> bool {
        (0..2).all(|k| self.lo[k] <= other.hi[k] && other.lo[k] <= self.hi[k])
    }
}

pub(in crate::granite) struct Prior<'a> {
    pub recipe: &'a RockRecipe,
    groups: BTreeMap<u64, &'a [RockInstance]>,
    dirty: Vec<Bounds>,
    changed_ids: BTreeSet<u64>,
}

impl<'a> Prior<'a> {
    pub fn new(
        old: &'a TerrainCook,
        changes: &TerrainChangeSet,
        next: &RockRecipe,
        library: &RockLibrary,
        grid: TerrainGrid,
    ) -> Option<Self> {
        if old.surface().grid() != grid {
            return None;
        }
        let old_field = old.rocks()?;
        let recipe = old.document().bedrock.as_ref()?.rocks.as_ref()?;
        let pins = |r: &'a RockRecipe| r.pins.iter().map(|v| (v.id, v)).collect::<BTreeMap<_, _>>();
        let before = pins(recipe);
        let after: BTreeMap<_, _> = next.pins.iter().map(|v| (v.id, v)).collect();
        let mut groups = BTreeMap::new();
        let mut tail = &old_field.instances[..];
        while let Some(root) = tail.first() {
            let n = 1 + tail[1..]
                .iter()
                .take_while(|r| r.parent == Some(root.id))
                .count();
            if !before.contains_key(&root.id) {
                groups.insert(root.id, &tail[..n]);
            }
            tail = &tail[n..];
        }
        // The falling fan travels at most 24 * .78 m, then 2.68 * 2.17 m.
        // Slabs can offset their siblings by 15 m and stretch the plinth
        // to 32 m. Include all LOD and collision radii, plus the gradient
        // and height interpolation stencil at the last support point.
        let radius = library
            .prototypes
            .iter()
            .flat_map(|p| p.lods.iter().chain([&p.collision]))
            .flat_map(|m| &m.positions)
            .map(|p| p.dot(*p))
            .fold(0_f32, f32::max)
            .sqrt();
        let margin = (28. + 4. * radius).max(15. + 32. * radius)
            + (2. * grid.spacing()).max(super::super::shore::REACH);
        let mut dirty = Vec::new();
        for &id in changes
            .bedrock
            .iter()
            .chain(&changes.collision)
            .chain(&changes.drainage)
        {
            let lo = grid.tile_origin(id);
            dirty.push(
                Bounds {
                    lo: grid.world(lo),
                    hi: grid.world(lo.map(|v| v + grid.cells())),
                }
                .expanded(margin),
            );
        }
        for (a, b) in [(recipe, next), (next, recipe)] {
            for reserve in &a.reserves {
                if !b.reserves.contains(reserve) {
                    let path = Path::new(&reserve.area);
                    dirty.push(
                        Bounds {
                            lo: path.lo,
                            hi: path.hi,
                        }
                        .expanded(margin),
                    );
                }
            }
        }
        let mut changed_ids = BTreeSet::new();
        for &id in before.keys().chain(after.keys()) {
            let a = before.get(&id);
            let b = after.get(&id);
            if a == b || !changed_ids.insert(id) {
                continue;
            }
            // Moving a pin invalidates both footprints and the group's
            // original procedural address, even when far from both.
            for pin in [a, b].into_iter().flatten() {
                let pose = pin.pose;
                let r = pose.size.x().max(pose.size.z()) * 0.5;
                dirty.push(Bounds::around(
                    [pose.center.x(), pose.center.z()],
                    margin + r,
                ));
            }
        }
        let a: BTreeSet<_> = recipe.excluded.iter().copied().collect();
        let b: BTreeSet<_> = next.excluded.iter().copied().collect();
        changed_ids.extend(a.symmetric_difference(&b).copied());
        // A frozen member can have fallen back to a standalone placement.
        // Always recheck its generating group, including when it is unfrozen.
        changed_ids.extend(recipe.frozen.iter().chain(&next.frozen).map(|p| p.id));
        Some(Self {
            recipe,
            groups,
            dirty,
            changed_ids,
        })
    }

    pub fn copy_group(
        &self,
        key: u64,
        center: [f32; 2],
        half_span: f32,
        out: &mut Vec<RockInstance>,
    ) -> bool {
        let bounds = Bounds::around(center, half_span);
        if self.dirty.iter().any(|b| b.overlaps(bounds))
            || (!self.changed_ids.is_empty()
                && (0..=12).any(|part| self.changed_ids.contains(&feature(key, part))))
        {
            return false;
        }
        if let Some(group) = self.groups.get(&feature(key, 0)) {
            out.extend_from_slice(group);
        }
        true
    }
}
