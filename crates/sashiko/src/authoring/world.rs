//! Operation lists are applied to an isolated snapshot. Projects supply
//! brush rules, budgets, vocabulary and the final gameplay constraints.
use crate::asset::world::{
    BiomeMap, Grid, Placement, Sample, WorldSource,
    biome::{BiomeDefinition, InstanceEdit, Paint, ScatterRule, parse_id},
};
use std::collections::{BTreeMap, HashMap};

mod area;
use crate::space::sculpt::Stroke;
pub use area::Area;
use area::Point;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Coordinates and radius are in metres in the authoring API.
    Sculpt {
        stroke: Stroke,
    },
    Add {
        item: Placement,
    },
    Move {
        id: String,
        x: i16,
        z: i16,
        scale: Option<u8>,
        turn: Option<u8>,
    },
    Remove {
        id: String,
    },
    SetBiome {
        area: Area,
        biome: String,
        strength: f32,
    },
    SetEnvironment {
        area: Area,
        field: String,
        value: f32,
    },
    SetDensity {
        area: Area,
        rule: String,
        multiplier: f32,
    },
    UpdateBiome {
        id: String,
        definition: Box<BiomeDefinition>,
    },
    UpdateScatter {
        id: String,
        rule: Box<ScatterRule>,
    },
    ExcludeGenerated {
        id: String,
    },
    PinGenerated {
        id: String,
    },
    /// Moving a generated instance pins it. Y is always derived from terrain.
    MoveGenerated {
        id: String,
        xz: [f32; 2],
        yaw: Option<f32>,
        scale: Option<f32>,
    },
    ClearOverride {
        target: OverrideTarget,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "layer", rename_all = "snake_case", deny_unknown_fields)]
pub enum OverrideTarget {
    Biome { area: Area },
    Environment { area: Area, field: String },
    Density { area: Area, rule: String },
    Generated { id: String },
}

/// Two proposals writing the same address must declare an order. Independent
/// fields or rules may share points. Additive sculpting already has an order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum EditKey<'a> {
    Placement(&'a str),
    Instance(&'a str),
    Definition(&'a str),
    Scatter(&'a str),
    Biome(Point),
    Environment(&'a str, Point),
    Density(&'a str, Point),
}

impl Operation {
    pub fn writes(&self, grid: &Grid) -> Result<Vec<EditKey<'_>>, String> {
        use EditKey::*;
        use OverrideTarget as T;
        Ok(match self {
            Self::Sculpt { .. } => vec![],
            Self::Add { item } => vec![Placement(&item.id)],
            Self::Remove { id } | Self::Move { id, .. } => vec![Placement(id)],
            Self::UpdateBiome { id, .. } => vec![Definition(id)],
            Self::UpdateScatter { id, .. } => vec![Scatter(id)],
            Self::PinGenerated { id }
            | Self::ExcludeGenerated { id }
            | Self::MoveGenerated { id, .. }
            | Self::ClearOverride {
                target: T::Generated { id },
            } => vec![Instance(id)],
            Self::SetBiome { area, .. }
            | Self::ClearOverride {
                target: T::Biome { area },
            } => area.points(grid)?.into_iter().map(Biome).collect(),
            Self::SetDensity { area, rule, .. }
            | Self::ClearOverride {
                target: T::Density { area, rule },
            } => area
                .points(grid)?
                .into_iter()
                .map(|p| Density(rule, p))
                .collect(),
            Self::SetEnvironment { area, field, .. }
            | Self::ClearOverride {
                target: T::Environment { area, field },
            } => area
                .points(grid)?
                .into_iter()
                .map(|p| Environment(field, p))
                .collect(),
        })
    }
}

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

/// Resolve IDs against the original cook. An earlier density or biome change
/// must not silently redirect a later instruction to a different instance.
pub fn apply(
    mut draft: WorldSource,
    grid: &Grid,
    original: Option<&BiomeMap>,
    operations: &[Operation],
    sculpt: impl Fn(&mut Vec<Sample>, Stroke) -> Result<(), &'static str>,
) -> Result<WorldSource, String> {
    let mut instances = None;
    for (index, op) in operations.iter().enumerate() {
        let mut apply_one = || -> Result<(), String> {
            use Operation::*;
            use OverrideTarget as T;
            let items = &mut draft.layers.placements;
            let find = |id: &str| {
                items
                    .iter()
                    .position(|p| p.id == id)
                    .ok_or_else(|| format!("unknown manual placement {id}"))
            };
            match op {
                Sculpt { stroke } => sculpt(&mut draft.layers.terrain, *stroke)?,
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
                _ => {
                    let source = draft
                        .biomes
                        .as_mut()
                        .ok_or("project has no biome catalog")?;
                    let edits = &mut source.edits;
                    match op {
                        UpdateBiome { id, definition } => {
                            *source
                                .definitions
                                .get_mut(id)
                                .ok_or_else(|| format!("unknown biome {id}"))? =
                                (**definition).clone();
                        }
                        UpdateScatter { id, rule } => {
                            *source
                                .catalog
                                .rules
                                .get_mut(id)
                                .ok_or_else(|| format!("unknown scatter rule {id}"))? =
                                (**rule).clone();
                        }
                        SetBiome {
                            area,
                            biome,
                            strength,
                        } => {
                            for p in area.points(grid)? {
                                edits.biomes.insert(
                                    p,
                                    Paint {
                                        biome: biome.clone(),
                                        strength: *strength,
                                    },
                                );
                            }
                        }
                        ClearOverride {
                            target: T::Biome { area },
                        } => {
                            for p in area.points(grid)? {
                                edits.biomes.remove(&p);
                            }
                        }
                        SetEnvironment { area, field, .. }
                        | ClearOverride {
                            target: T::Environment { area, field },
                        } => {
                            if !source.catalog.fields.contains_key(field) {
                                return Err(format!("unknown or derived field {field}"));
                            }
                            let value = if let SetEnvironment { value, .. } = op {
                                Some(*value)
                            } else {
                                None
                            };
                            paint_values(&mut edits.environment, field, area.points(grid)?, value);
                        }
                        SetDensity { area, rule, .. }
                        | ClearOverride {
                            target: T::Density { area, rule },
                        } => {
                            if !source.catalog.rules.contains_key(rule) {
                                return Err(format!("unknown scatter rule {rule}"));
                            }
                            let value = if let SetDensity { multiplier, .. } = op {
                                Some(*multiplier)
                            } else {
                                None
                            };
                            paint_values(&mut edits.density, rule, area.points(grid)?, value);
                        }
                        ClearOverride {
                            target: T::Generated { id },
                        } => {
                            let key = parse_id(id).map_err(|e| e.to_string())?;
                            edits
                                .instances
                                .remove(&key)
                                .ok_or_else(|| format!("no override for {id}"))?;
                        }
                        PinGenerated { id }
                        | MoveGenerated { id, .. }
                        | ExcludeGenerated { id } => {
                            let key = parse_id(id).map_err(|e| e.to_string())?;
                            let map = original.ok_or("missing baseline for generated ID")?;
                            let ids = instances.get_or_insert_with(|| {
                                map.instances()
                                    .filter(|g| !map.rules()[g.rule as usize].ground_cover)
                                    .map(|g| (g.id, g))
                                    .collect::<HashMap<_, _>>()
                            });
                            let g = ids
                                .get(&key)
                                .ok_or_else(|| format!("unknown or ground cover ID {id}"))?;
                            let rule = map.rules()[g.rule as usize].id.clone();
                            let (xz, yaw, scale) = match edits.instances.get(&key) {
                                Some(InstanceEdit::Pin { xz, yaw, scale, .. }) => {
                                    (*xz, *yaw, *scale)
                                }
                                Some(InstanceEdit::Exclude { .. }) => {
                                    return Err(format!("clear excluded ID {id} first"));
                                }
                                None => (g.xz, g.yaw, g.scale),
                            };
                            let edit = match op {
                                ExcludeGenerated { .. } => InstanceEdit::Exclude { rule, xz },
                                MoveGenerated {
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
                                _ => InstanceEdit::Pin {
                                    rule,
                                    xz,
                                    yaw,
                                    scale,
                                },
                            };
                            edits.instances.insert(key, edit);
                        }
                        _ => unreachable!(),
                    }
                }
            }
            Ok(())
        };
        apply_one().map_err(|e| format!("operation {index}: {e}"))?;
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
