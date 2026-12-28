use super::*;
use crate::TerrainCook;
use sashiko_terrain::{RockField, RockInstance, RockKind, RockPose, TerrainGrid};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RockRecipe {
    pub pins: Vec<RockPin>,
    /// Captured generated forms keep their neighbours. A manual transform
    /// promotes a snapshot to a pin with its own clearance.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub frozen: Vec<RockPin>,
    /// World-space rules are independent of the tile layout. Pins take
    /// precedence over all procedural candidates, including pinned IDs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RockRule>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<RockGuide>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reserves: Vec<RockReserve>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<u64>,
    /// Keep the same silhouettes for the neutral material comparison.
    pub mineral_surface: bool,
}

impl Default for RockRecipe {
    fn default() -> Self {
        Self {
            pins: vec![],
            frozen: vec![],
            rules: vec![],
            guides: vec![],
            reserves: vec![],
            excluded: vec![],
            mineral_surface: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockPin {
    pub id: u64,
    pub prototype: u16,
    pub kind: RockKind,
    pub pose: RockPose,
}

impl From<&RockInstance> for RockPin {
    fn from(rock: &RockInstance) -> Self {
        Self {
            id: rock.id,
            kind: rock.kind,
            prototype: rock.prototype,
            pose: rock.pose,
        }
    }
}

impl RockRecipe {
    pub(crate) fn validate(&self, grid: TerrainGrid) -> io::Result<()> {
        let mut rules = std::collections::BTreeSet::new();
        let mut candidates = 0_u64;
        for rule in &self.rules {
            if !rules.insert(rule.id) {
                return Err(invalid("duplicate rock rule"));
            }
            candidates = candidates.saturating_add(rule.validate(grid)?);
        }
        let mut ids = std::collections::BTreeSet::new();
        for guide in &self.guides {
            if !ids.insert(guide.id) {
                return Err(invalid("duplicate rock guide"));
            }
            candidates = candidates.saturating_add(guide.validate(grid)?);
        }
        if candidates
            .saturating_add(self.pins.len() as u64)
            .saturating_add(self.frozen.len() as u64)
            > 1_048_576
            || self.reserves.len() > 4096
            || self.excluded.len() > 1_048_576
        {
            return Err(invalid("rock candidates exceed cook window"));
        }
        ids.clear();
        for region in &self.reserves {
            if region.id == 0 || !ids.insert(region.id) {
                return Err(invalid("invalid rock reservation"));
            }
            region.area.validate(grid)?;
        }
        ids.clear();
        for &id in &self.excluded {
            if id == 0 || !ids.insert(id) {
                return Err(invalid("invalid excluded rock"));
            }
        }
        for pin in self.pins.iter().chain(&self.frozen) {
            let c = pin.pose.center;
            if !pin.pose.valid()
                || pin.id == 0
                || !ids.insert(pin.id)
                || pin.prototype as usize >= RIVER_STONES.end
                || !grid.contains([c.x(), c.z()])
            {
                return Err(invalid("invalid pinned rock"));
            }
        }
        Ok(())
    }
}

pub(crate) fn prepare(
    cook: &TerrainCook,
    previous: Option<&TerrainCook>,
    changes: Option<&sashiko_terrain::TerrainChangeSet>,
    work: &mut PlacementWork,
) -> io::Result<Option<Arc<RockField>>> {
    let doc = cook.document();
    let Some(region) = &doc.bedrock else {
        return Ok(None);
    };
    let Some(recipe) = &region.rocks else {
        return Ok(None);
    };
    let strata = cook
        .bedrock()
        .ok_or_else(|| invalid("missing rock strata"))?;
    let grid = strata.grid();
    let river_stones = recipe
        .pins
        .iter()
        .chain(&recipe.frozen)
        .any(|p| RIVER_STONES.contains(&(p.prototype as usize)));
    let anchored = |&RockPin {
                        id,
                        prototype,
                        kind,
                        pose,
                    }: &RockPin|
     -> io::Result<RockInstance> {
        let xz = [pose.center.x(), pose.center.z()];
        let s = strata
            .nearest(xz)
            .ok_or_else(|| invalid("rock center outside terrain"))?;
        let rolled = RIVER_STONES.contains(&(prototype as usize));
        let mut wetness = shore::moisture(cook.surface(), pose.center, s.wetness);
        if rolled {
            // The material's vertical coordinate spans 0.45 across the
            // entire stone. Leave the sunlit crown drier than the toe.
            let q = cook
                .surface()
                .query(xz)
                .ok_or_else(|| invalid("missing stream bed"))?;
            let stage = q.elevation + q.river_depth;
            let band = 0.47 + 0.45 * (stage - pose.center.y()) / pose.size.y();
            wetness = (0.14 * wetness + 0.86 * band).clamp(0.22, 0.88);
        }
        Ok(RockInstance {
            id,
            parent: None,
            owner: grid
                .tile_at(xz)
                .ok_or_else(|| invalid("pin outside terrain"))?,
            prototype,
            kind,
            pose,
            weathering: if rolled {
                0.58 + 0.38 * s.weathering
            } else {
                s.weathering
            },
            wetness,
        })
    };
    let mut instances = recipe
        .pins
        .iter()
        .map(anchored)
        .collect::<io::Result<Vec<_>>>()?;
    // Authored transforms and regional directions never invalidate the immutable
    // shells and mineral maps. Share them across edits, including undo.
    let cached = previous
        .filter(|p| {
            p.document().recipe.seed == doc.recipe.seed
                && p.document()
                    .bedrock
                    .as_ref()
                    .is_some_and(|r| r.weathering == region.weathering)
        })
        .and_then(TerrainCook::rocks)
        .filter(|field| (field.library.prototypes.len() > PROTOTYPES) == river_stones);
    let library = match cached {
        Some(old) => old.library.clone(),
        None => {
            let mut models = library(doc.recipe.seed, region.weathering)?;
            if river_stones {
                for i in RIVER_STONES {
                    models.prototypes.push(prototype(doc.recipe.seed, i, 0.83)?);
                }
            }
            Arc::new(models)
        }
    };
    let prior = previous
        .zip(changes)
        .filter(|_| cached.is_some())
        .and_then(|(p, c)| distribution::Prior::new(p, c, recipe, &library, grid));
    distribution::Reach::new(cook.surface(), strata, &library, recipe).scatter(
        doc.recipe.seed,
        prior.as_ref(),
        work,
        &mut instances,
    )?;
    if !recipe.frozen.is_empty() {
        let mut absent: std::collections::BTreeSet<_> =
            recipe.frozen.iter().map(|p| p.id).collect();
        for r in &instances {
            absent.remove(&r.id);
        }
        for pin in &recipe.frozen {
            if absent.contains(&pin.id) {
                instances.push(anchored(pin)?);
            }
        }
    }
    // Match published page order without ever separating a child from its
    // owner. Within a page keep the author's order and then the rule order.
    instances.sort_by_key(|p| [p.owner[1], p.owner[0]]);
    if let Some(old) = cached
        && old.instances == instances
        && old.mineral_surface == recipe.mineral_surface
    {
        return Ok(Some(old.clone()));
    }
    let field = RockField {
        library,
        instances,
        mineral_surface: recipe.mineral_surface,
    };
    field.validate_placements(grid).map_err(invalid)?;
    Ok(Some(Arc::new(field)))
}
