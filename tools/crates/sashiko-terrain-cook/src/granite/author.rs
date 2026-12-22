//! Authored constraints on the procedural field. Their identifiers are source
//! addresses. They do not depend on the order of patches in a cooked file.
use super::{RockPin, invalid};
use crate::{BedrockPatch, BedrockSettings, BrushPath, TerrainAddress};
use sashiko_terrain::{RockKind, TerrainGrid};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockGuide {
    pub id: u64,
    pub path: BrushPath,
    pub kind: RockKind,
    /// Distance between anchors along the interpolated path.
    pub step_m: f32,
    /// Nominal long axis. The path radius controls lateral scatter.
    pub span_m: f32,
}

impl RockGuide {
    pub(super) fn validate(&self, grid: TerrainGrid) -> io::Result<u64> {
        self.path.validate(grid)?;
        let limits = match self.kind {
            RockKind::Wall => 2. ..=18.,
            RockKind::Block => 0.6..=4.,
            RockKind::Scree => 0.08..=0.4,
        };
        if self.id == 0
            || self.path.points.len() < 2
            || !(0.2..=64.).contains(&self.step_m)
            || !limits.contains(&self.span_m)
            || self.path.radius > 64.
        {
            return Err(invalid("invalid rock guide"));
        }
        let path = crate::edit::Path::new(&self.path);
        let length = path.segments().map(|(_, _, len)| len as f64).sum::<f64>();
        if !(0.001..=65_536.).contains(&length) {
            return Err(invalid("invalid rock guide length"));
        }
        // At most twelve children per group, including the first anchor.
        Ok(((length / f64::from(self.step_m)).ceil() as u64 + 1) * 13)
    }
}

/// A footprint kept clear of generated geometry. Existing pins always win.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockReserve {
    pub id: u64,
    pub area: BrushPath,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum RockEdit {
    Freeze { rock: RockPin },
    Rule { rule: super::RockRule },
    RemoveRule { id: u32 },
    Pin { rock: RockPin },
    Unpin { id: u64 },
    Exclude { id: u64 },
    Restore { id: u64 },
    Guide { guide: RockGuide },
    RemoveGuide { id: u64 },
    Reserve { reserve: RockReserve },
    RemoveReserve { id: u64 },
    Strata { patch: BedrockPatch },
    RemoveStrata { id: u64 },
}

fn put<T>(entries: &mut Vec<T>, new: T, id: impl Fn(&T) -> u64) {
    if let Some(slot) = entries.iter_mut().find(|v| id(v) == id(&new)) {
        *slot = new;
    } else {
        entries.push(new);
    }
}

pub(crate) fn check_pins(
    previous: &crate::TerrainCook,
    cook: &crate::TerrainCook,
    operations: &[crate::TerrainOperation],
) -> io::Result<()> {
    let Some(r) = cook
        .document()
        .bedrock
        .as_ref()
        .and_then(|b| b.rocks.as_ref())
    else {
        return Ok(());
    };
    let mut ids = std::collections::BTreeSet::new();
    for op in operations {
        if let crate::TerrainOperation::Rocks {
            edit: RockEdit::Freeze { rock },
        } = op
            && !previous.rocks().is_some_and(|f| {
                f.instances
                    .iter()
                    .any(|p| p.id == rock.id && RockPin::from(p) == *rock)
            })
        {
            return Err(invalid("the selected rock has changed"));
        }
        if let crate::TerrainOperation::Rocks {
            edit: RockEdit::Pin { rock } | RockEdit::Freeze { rock },
        } = op
        {
            ids.insert(rock.id);
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    let bed = cook.bedrock().ok_or_else(|| invalid("missing bedrock"))?;
    let field = cook
        .rocks()
        .ok_or_else(|| invalid("missing rock library"))?;
    for pin in r
        .pins
        .iter()
        .chain(&r.frozen)
        .filter(|p| ids.contains(&p.id))
    {
        let shell = &field.library.prototypes[pin.prototype as usize].collision;
        let support = super::RockSupport::for_kind(cook.surface(), bed, shell, pin.pose, pin.kind);
        if support.blocked {
            return Err(invalid(
                "岩が道路、河岸、保護範囲または地形の外側にかかります",
            ));
        }
        if !support.grounded() {
            return Err(invalid(
                "岩が浮くか埋もれます。高さ、位置か大きさを調整してください",
            ));
        }
    }
    Ok(())
}

fn remove<T>(entries: &mut Vec<T>, matches: impl Fn(&T) -> bool) -> io::Result<()> {
    let i = entries
        .iter()
        .position(matches)
        .ok_or_else(|| invalid("missing rock edit target"))?;
    entries.remove(i);
    Ok(())
}

impl RockEdit {
    pub(crate) fn address(&self) -> TerrainAddress {
        use TerrainAddress as A;
        match self {
            Self::Pin { rock } | Self::Freeze { rock } => A::Rock(rock.id),
            Self::Rule { rule } => A::RockRule(rule.id),
            Self::RemoveRule { id } => A::RockRule(*id),
            Self::Unpin { id } | Self::Exclude { id } | Self::Restore { id } => A::Rock(*id),
            Self::Guide { guide } => A::Guide(guide.id),
            Self::RemoveGuide { id } => A::Guide(*id),
            Self::Reserve { reserve } => A::Reserve(reserve.id),
            Self::RemoveReserve { id } => A::Reserve(*id),
            Self::Strata { patch } => A::Strata(patch.id),
            Self::RemoveStrata { id } => A::Strata(*id),
        }
    }

    pub(crate) fn apply(&self, region: &mut BedrockSettings) -> io::Result<()> {
        match self {
            Self::Strata { patch } => {
                put(&mut region.patches, patch.clone(), |p| p.id);
                return Ok(());
            }
            Self::RemoveStrata { id } => return remove(&mut region.patches, |p| p.id == *id),
            _ => {}
        }
        let r = region.rocks.get_or_insert_default();
        match self {
            Self::Freeze { rock } => put(&mut r.frozen, *rock, |p| p.id),
            Self::Rule { rule } => put(&mut r.rules, *rule, |p| u64::from(p.id)),
            Self::RemoveRule { id } => remove(&mut r.rules, |p| p.id == *id)?,
            Self::Pin { rock } => {
                r.frozen.retain(|p| p.id != rock.id);
                put(&mut r.pins, *rock, |p| p.id);
            }
            Self::Unpin { id } => {
                if r.frozen.iter().any(|p| p.id == *id) {
                    remove(&mut r.frozen, |p| p.id == *id)?;
                } else {
                    remove(&mut r.pins, |p| p.id == *id)?;
                }
            }
            Self::Exclude { id } => put(&mut r.excluded, *id, |n| *n),
            Self::Restore { id } => remove(&mut r.excluded, |n| n == id)?,
            Self::Guide { guide } => put(&mut r.guides, guide.clone(), |p| p.id),
            Self::RemoveGuide { id } => remove(&mut r.guides, |p| p.id == *id)?,
            Self::Reserve { reserve } => put(&mut r.reserves, reserve.clone(), |p| p.id),
            Self::RemoveReserve { id } => remove(&mut r.reserves, |p| p.id == *id)?,
            Self::Strata { .. } | Self::RemoveStrata { .. } => unreachable!(),
        }
        Ok(())
    }
}
