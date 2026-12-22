use super::*;
use crate::TerrainCook;
use sashiko_terrain::{RockField, RockInstance, RockKind, RockPose, TerrainGrid, TileId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RockRecipe {
    pub pins: Vec<RockPin>,
    /// Keep the same silhouettes for the neutral material comparison.
    pub mineral_surface: bool,
}

impl Default for RockRecipe {
    fn default() -> Self {
        Self {
            pins: vec![],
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
        Some(old)
            if old.instances == instances && old.mineral_surface == recipe.mineral_surface =>
        {
            return Ok(Some(old.clone()));
        }
        Some(old) => old.library.clone(),
        None => Arc::new(library(doc.recipe.seed, region.weathering)?),
    };
    let field = RockField {
        library,
        instances,
        mineral_surface: recipe.mineral_surface,
    };
    field.validate_placements(grid).map_err(invalid)?;
    Ok(Some(Arc::new(field)))
}
