//! Operation lists are applied to an isolated snapshot. Projects supply
//! brush rules, budgets, vocabulary and the final gameplay constraints.
use crate::Stroke;
use crate::{
    Grid, Placement,
    biome::{BiomeDefinition, ScatterRule},
};
use serde::{Deserialize, Serialize};

mod area;
mod terrain;
pub use terrain::{Grade, Measurement, Surface, TerrainRules};
mod edit;
pub use area::Area;
use area::Point;
pub use edit::apply;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Coordinates and radius are in metres in the authoring API.
    Sculpt {
        stroke: Stroke,
    },
    Grade {
        area: Area,
        target: Grade,
        #[serde(default)]
        feather: f32,
    },
    SetMaterial {
        area: Area,
        material: String,
        strength: f32,
    },
    PutRoute {
        route: crate::route::Route,
    },
    RemoveRoute {
        id: String,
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
    Material { area: Area },
    Environment { area: Area, field: String },
    Density { area: Area, rule: String },
    Generated { id: String },
}

/// Two proposals writing the same address must declare an order. Independent
/// fields or rules may share points. Sculpt and grade share an elevation layer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum EditKey<'a> {
    Placement(&'a str),
    Instance(&'a str),
    Definition(&'a str),
    Scatter(&'a str),
    Biome(Point),
    Grade(Point),
    Material(Point),
    Route(&'a str),
    Environment(&'a str, Point),
    Density(&'a str, Point),
}

impl Operation {
    pub fn writes(&self, grid: &Grid) -> Result<Vec<EditKey<'_>>, String> {
        use EditKey::*;
        use OverrideTarget as T;
        Ok(match self {
            Self::Sculpt { stroke } => {
                let step = f32::from(grid.step_m);
                let [x, z] = stroke.center.map(|v| v / step);
                let radius = stroke.radius / step;
                Area::Circle {
                    center: stroke.center,
                    radius: stroke.radius,
                }
                .points(grid)?
                .into_iter()
                .filter(|[i, j]| (f32::from(*i) - x).hypot(f32::from(*j) - z) < radius)
                .map(Grade)
                .collect()
            }
            Self::Grade { area, .. } => area.points(grid)?.into_iter().map(Grade).collect(),
            Self::SetMaterial { area, .. }
            | Self::ClearOverride {
                target: T::Material { area },
            } => area.points(grid)?.into_iter().map(Material).collect(),
            Self::PutRoute { route } => vec![Route(&route.id)],
            Self::RemoveRoute { id } => vec![Route(id)],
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
