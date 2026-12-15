//! Compute the effect of the selected combination from the two immutable
//! cooks. Counts do not add up individual proposals, which may interact.
use crate::{Operation, Result, invalid};
use sashiko::asset::world::{BiomeMap, Generated};
use sashiko::authoring::world::EditKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub added: usize,
    pub removed: usize,
    pub moved: usize,
    pub modified: usize,
    pub pinned: usize,
    pub unpinned: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Impact {
    pub cells: BTreeSet<[u16; 2]>,
    pub edited_points: usize,
    pub changed_samples: usize,
    pub by_rule: BTreeMap<String, Changes>,
}

impl Impact {
    pub(crate) fn compare(base: &BiomeMap, after: &BiomeMap, ops: &[Operation]) -> Result<Self> {
        let grid = base.grid();
        let mut result = Self::default();
        let mut edited = BTreeSet::new();
        for op in ops {
            for key in op.writes(grid).map_err(invalid)? {
                if let EditKey::Scatter(rule) | EditKey::Density(rule, _) = key {
                    result.by_rule.entry(rule.to_owned()).or_default();
                }
                if let EditKey::Biome(p)
                | EditKey::Environment(_, p)
                | EditKey::Density(_, p)
                | EditKey::Grade(p)
                | EditKey::Material(p) = key
                    && edited.insert(p)
                {
                    result.cells.insert(grid.owner(p, true)?);
                }
            }
        }
        result.edited_points = edited.len();
        for p in after.changed_samples(base)? {
            result.changed_samples += 1;
            result.cells.insert(grid.owner(p, true)?);
        }
        let mut original = base
            .instances()
            .map(|g| (g.id, g))
            .collect::<HashMap<_, _>>();
        let cell = |g: &Generated| grid.region(g.xz).expect("validated scatter coordinate");
        for g in after.instances() {
            let rule = &after.rules()[g.rule as usize];
            if let Some(old) = original.remove(&g.id) {
                let previous = &base.rules()[old.rule as usize];
                if old == g && previous == rule {
                    continue;
                }
                if previous.id != rule.id {
                    return Err(invalid("generated ID changed rule"));
                }
                let count = result.by_rule.entry(rule.id.clone()).or_default();
                count.moved += usize::from(old.xz != g.xz);
                count.modified += usize::from(
                    old.scale != g.scale || old.yaw != g.yaw || previous.asset != rule.asset,
                );
                count.pinned += usize::from(!old.pinned && g.pinned);
                count.unpinned += usize::from(old.pinned && !g.pinned);
                result.cells.insert(cell(old));
            } else {
                let count = result.by_rule.entry(rule.id.clone()).or_default();
                count.added += 1;
                count.pinned += usize::from(g.pinned);
            }
            result.cells.insert(cell(g));
        }
        for old in original.into_values() {
            let rule = &base.rules()[old.rule as usize];
            let count = result.by_rule.entry(rule.id.clone()).or_default();
            count.removed += 1;
            count.unpinned += usize::from(old.pinned);
            result.cells.insert(cell(old));
        }
        Ok(result)
    }

    #[cfg(feature = "studio")]
    pub(crate) fn summary(&self) -> String {
        use std::fmt::Write;
        let mut message = format!(
            "景観の差分　{} 区画　指定 {} 点　地表の変化 {} 点",
            self.cells.len(),
            self.edited_points,
            self.changed_samples
        );
        for (rule, c) in &self.by_rule {
            let _ = write!(
                message,
                "\n{rule}　追加 {}　除外 {}　移動 {}　変更 {}　固定 {}　解除 {}",
                c.added, c.removed, c.moved, c.modified, c.pinned, c.unpinned
            );
        }
        message
    }
}
