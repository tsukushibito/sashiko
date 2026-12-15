//! The project supplies the terrain brush. Each operation has access to an
//! owned draft and, only for individual edits, an immutable original index.
use super::{Operation, OverrideTarget, Point, TerrainRules};
use crate::asset::world::{
    BiomeMap, Generated, Grid, WorldSource,
    biome::{BiomeSource, CellEdits, InstanceEdit, MaterialPaint, Paint, parse_id},
};
use std::collections::{BTreeMap, HashMap};

fn paint_values(
    rows: &mut BTreeMap<Point, BTreeMap<String, f32>>,
    name: &str,
    points: Vec<Point>,
    value: Option<f32>,
) {
    for p in points {
        if let Some(v) = value {
            rows.entry(p).or_default().insert(name.to_owned(), v);
        } else if let Some(row) = rows.get_mut(&p) {
            row.remove(name);
            if row.is_empty() {
                rows.remove(&p);
            }
        }
    }
}

struct Instances<'a> {
    base: Option<&'a BiomeMap>,
    index: Option<HashMap<u64, &'a Generated>>,
}

impl Instances<'_> {
    fn change(&mut self, edits: &mut CellEdits, id: &str, op: &Operation) -> Result<(), String> {
        let key = parse_id(id).map_err(|e| e.to_string())?;
        let map = self.base.ok_or("missing baseline for generated ID")?;
        let ids = self.index.get_or_insert_with(|| {
            map.instances()
                .filter(|g| !map.rules()[g.rule as usize].ground_cover)
                .map(|g| (g.id, g))
                .collect()
        });
        let g = ids
            .get(&key)
            .ok_or_else(|| format!("unknown or ground cover ID {id}"))?;
        let rule = map.rules()[g.rule as usize].id.clone();
        let (xz, yaw, scale) = match edits.instances.get(&key) {
            Some(InstanceEdit::Pin { xz, yaw, scale, .. }) => (*xz, *yaw, *scale),
            Some(InstanceEdit::Exclude { .. }) => {
                return Err(format!("clear excluded ID {id} first"));
            }
            None => (g.xz, g.yaw, g.scale),
        };
        let change = match op {
            Operation::ExcludeGenerated { .. } => InstanceEdit::Exclude { rule, xz },
            Operation::MoveGenerated {
                xz,
                yaw: new_yaw,
                scale: new_scale,
                ..
            } => InstanceEdit::Pin {
                rule,
                xz: *xz,
                yaw: new_yaw.unwrap_or(yaw),
                scale: new_scale.unwrap_or(scale),
            },
            Operation::PinGenerated { .. } => InstanceEdit::Pin {
                rule,
                xz,
                yaw,
                scale,
            },
            _ => return Err("not a generated instance operation".into()),
        };
        edits.instances.insert(key, change);
        Ok(())
    }
}

fn biomes(source: &mut WorldSource) -> Result<&mut BiomeSource, String> {
    source
        .biomes
        .as_mut()
        .ok_or_else(|| "project has no biome catalog".into())
}

fn clear(target: &OverrideTarget, grid: &Grid, source: &mut BiomeSource) -> Result<(), String> {
    let edits = &mut source.edits;
    match target {
        OverrideTarget::Material { area } => {
            for p in area.points(grid)? {
                edits.materials.remove(&p);
            }
        }
        OverrideTarget::Biome { area } => {
            for p in area.points(grid)? {
                edits.biomes.remove(&p);
            }
        }
        OverrideTarget::Density { area, rule } => {
            if !source.catalog.rules.contains_key(rule) {
                return Err(format!("unknown scatter rule {rule}"));
            }
            paint_values(&mut edits.density, rule, area.points(grid)?, None);
        }
        OverrideTarget::Environment { area, field } => {
            if !source.catalog.fields.contains_key(field) {
                return Err(format!("unknown or derived field {field}"));
            }
            paint_values(&mut edits.environment, field, area.points(grid)?, None);
        }
        OverrideTarget::Generated { id } => {
            let key = parse_id(id).map_err(|e| e.to_string())?;
            edits
                .instances
                .remove(&key)
                .ok_or_else(|| format!("no override for {id}"))?;
        }
    }
    Ok(())
}

fn apply_one(
    op: &Operation,
    draft: &mut WorldSource,
    grid: &Grid,
    instances: &mut Instances<'_>,
    rules: TerrainRules,
) -> Result<(), String> {
    use Operation::*;
    let items = &mut draft.layers.placements;
    let find = |id: &str| {
        items
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| format!("unknown manual placement {id}"))
    };
    match op {
        Sculpt { stroke } => rules.brush(grid, &mut draft.layers.terrain, *stroke)?,
        Grade {
            area,
            target,
            feather,
        } => rules.grade(grid, &mut draft.layers.terrain, area, *target, *feather)?,
        PutRoute { route } => {
            match draft
                .routes
                .binary_search_by_key(&route.id.as_str(), |r| r.id.as_str())
            {
                Ok(i) => draft.routes[i].clone_from(route),
                Err(i) => draft.routes.insert(i, route.clone()),
            }
        }
        RemoveRoute { id } => {
            let i = draft
                .routes
                .binary_search_by_key(&id.as_str(), |r| r.id.as_str())
                .map_err(|_| format!("unknown route {id}"))?;
            draft.routes.remove(i);
        }
        SetMaterial {
            area,
            material,
            strength,
        } => {
            let paint = MaterialPaint {
                material: material.clone(),
                strength: *strength,
            };
            let edits = &mut biomes(draft)?.edits;
            for p in area.points(grid)? {
                edits.materials.insert(p, paint.clone());
            }
        }
        Add { item } => {
            if find(&item.id).is_ok() {
                return Err(format!("duplicate placement {}", item.id));
            }
            items.push(item.clone());
        }
        Remove { id } => {
            items.remove(find(id)?);
        }
        Move {
            id,
            x,
            z,
            scale,
            turn,
        } => {
            let i = find(id)?;
            let item = &mut items[i];
            item.x = *x;
            item.z = *z;
            item.scale = scale.unwrap_or(item.scale);
            item.turn = turn.unwrap_or(item.turn);
        }
        UpdateBiome { id, definition } => {
            biomes(draft)?
                .definitions
                .get_mut(id)
                .ok_or_else(|| format!("unknown biome {id}"))?
                .clone_from(definition);
        }
        UpdateScatter { id, rule } => {
            biomes(draft)?
                .catalog
                .rules
                .get_mut(id)
                .ok_or_else(|| format!("unknown scatter rule {id}"))?
                .clone_from(rule);
        }
        SetBiome {
            area,
            biome,
            strength,
        } => {
            let source = biomes(draft)?;
            let paint = Paint {
                biome: biome.clone(),
                strength: *strength,
            };
            for p in area.points(grid)? {
                source.edits.biomes.insert(p, paint.clone());
            }
        }
        SetEnvironment { area, field, value } => {
            let source = biomes(draft)?;
            if !source.catalog.fields.contains_key(field) {
                return Err(format!("unknown or derived field {field}"));
            }
            paint_values(
                &mut source.edits.environment,
                field,
                area.points(grid)?,
                Some(*value),
            );
        }
        SetDensity {
            area,
            rule,
            multiplier,
        } => {
            let source = biomes(draft)?;
            if !source.catalog.rules.contains_key(rule) {
                return Err(format!("unknown scatter rule {rule}"));
            }
            paint_values(
                &mut source.edits.density,
                rule,
                area.points(grid)?,
                Some(*multiplier),
            );
        }
        ClearOverride { target } => clear(target, grid, biomes(draft)?)?,
        PinGenerated { id } | MoveGenerated { id, .. } | ExcludeGenerated { id } => {
            instances.change(&mut biomes(draft)?.edits, id, op)?
        }
    }
    Ok(())
}

/// Resolve IDs against the original cook. An earlier density or biome change
/// must not silently redirect a later instruction to a different instance.
pub fn apply(
    mut draft: WorldSource,
    grid: &Grid,
    original: Option<&BiomeMap>,
    operations: &[Operation],
    rules: TerrainRules,
) -> Result<WorldSource, String> {
    let mut instances = Instances {
        base: original,
        index: None,
    };
    for (index, op) in operations.iter().enumerate() {
        apply_one(op, &mut draft, grid, &mut instances, rules)
            .map_err(|e| format!("operation {index}: {e}"))?;
    }
    draft
        .layers
        .placements
        .sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if let Some(biomes) = &draft.biomes {
        biomes.validate(grid).map_err(|e| e.to_string())?;
    }
    Ok(draft)
}
