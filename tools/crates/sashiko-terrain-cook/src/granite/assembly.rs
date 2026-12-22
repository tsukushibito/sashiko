use super::*;
use crate::TerrainCook;
use sashiko_terrain::{RockField, RockInstance, RockKind, RockPose, TerrainGrid, TileId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RockRecipe {
    pub pins: Vec<RockPin>,
    /// World-space rules are independent of the tile layout. Pins take
    /// precedence over all procedural candidates, including pinned IDs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RockRule>,
    /// Keep the same silhouettes for the neutral material comparison.
    pub mineral_surface: bool,
}

impl Default for RockRecipe {
    fn default() -> Self {
        Self {
            pins: vec![],
            rules: vec![],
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
        if candidates > 1_048_576 {
            return Err(invalid("rock candidates exceed cook window"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for pin in &self.pins {
            let c = pin.pose.center;
            if !pin.pose.valid()
                || pin.id == 0
                || !ids.insert(pin.id)
                || pin.prototype as usize >= PROTOTYPES
                || !grid.contains([c.x(), c.z()])
            {
                return Err(invalid("invalid pinned rock"));
            }
        }
        Ok(())
    }
}

pub(super) fn owner(g: TerrainGrid, xz: [f32; 2]) -> TileId {
    let q = g.lattice(xz);
    std::array::from_fn(|i| ((q[i] as usize / g.cells()) as u16).min(g.spec().tiles[i] - 1))
}

pub(crate) fn prepare(
    cook: &TerrainCook,
    previous: Option<&TerrainCook>,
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
    let mut instances = Vec::with_capacity(recipe.pins.len());
    for &RockPin {
        id,
        prototype,
        kind,
        pose,
    } in &recipe.pins
    {
        let xz = [pose.center.x(), pose.center.z()];
        let s = strata
            .nearest(xz)
            .ok_or_else(|| invalid("rock center outside terrain"))?;
        instances.push(RockInstance {
            id,
            parent: None,
            owner: owner(grid, xz),
            prototype,
            kind,
            pose,
            weathering: s.weathering,
            wetness: s.wetness,
        });
    }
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
        .and_then(TerrainCook::rocks);
    let library = match cached {
        Some(old) => old.library.clone(),
        None => Arc::new(library(doc.recipe.seed, region.weathering)?),
    };
    distribution::scatter(
        cook.surface(),
        strata,
        doc.recipe.seed,
        &library,
        recipe,
        &mut instances,
    )?;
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
