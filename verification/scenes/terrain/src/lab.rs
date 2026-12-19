//! Shared terrain, walking, fixed weather and editing fixtures. No window state.
use crate::Result;
use sashiko::{
    asset::Digest,
    environment::{
        Environment, Keyframe, SECOND, Snapshot, Time, Weather,
        water::{RainFlux, TerrainWater},
    },
    math::{Vec2, Vec3},
    physics::{Bodies, CapsuleMotor, PhysicsWorld, PreparedStaticMesh},
    terrain::{TerrainChangeSet, TerrainSnapshot},
};
use sashiko_world_cook::terrain::{
    BrushPath, TerrainCook, TerrainDocument, TerrainEffect, TerrainOperation, TerrainStroke,
};

pub fn ravine() -> TerrainDocument {
    serde_json::from_slice(include_bytes!("../ravine.json")).expect("embedded ravine")
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Scene {
    Generation,
    Erosion,
    Edit,
    Seam,
    Walk,
    Water,
    Rain,
    Gi,
    Fixed,
}
impl Scene {
    pub const ALL: [Self; 9] = [
        Self::Generation,
        Self::Erosion,
        Self::Edit,
        Self::Seam,
        Self::Walk,
        Self::Water,
        Self::Rain,
        Self::Gi,
        Self::Fixed,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Generation => "terrain-generation",
            Self::Erosion => "terrain-erosion",
            Self::Edit => "terrain-edit",
            Self::Seam => "terrain-seam",
            Self::Walk => "terrain-walk",
            Self::Water => "terrain-water",
            Self::Rain => "terrain-rain",
            Self::Gi => "terrain-rain-gi",
            Self::Fixed => "terrain-rain-gi-fixed",
        }
    }
    pub fn parse(value: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.name() == value)
            .ok_or_else(|| format!("unknown terrain route {value}").into())
    }
    pub fn storm(self) -> bool {
        matches!(self, Self::Water | Self::Rain | Self::Gi | Self::Fixed)
    }
}

pub fn mound() -> TerrainOperation {
    TerrainOperation::Draw {
        layer: 3,
        stroke: TerrainStroke {
            id: 1,
            area: BrushPath::circle([-7., 0.], 3.2),
            effect: TerrainEffect::Raise { metres: 1.25 },
        },
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Brush {
    Raise,
    Lower,
    Smooth,
    Level,
    Rock,
    Soil,
    Grass,
    Restore,
    Road,
    River,
}
impl Brush {
    pub const ALL: [Self; 10] = [
        Self::Raise,
        Self::Lower,
        Self::Smooth,
        Self::Level,
        Self::Rock,
        Self::Soil,
        Self::Grass,
        Self::Restore,
        Self::Road,
        Self::River,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Raise => "盛り土",
            Self::Lower => "掘る",
            Self::Smooth => "ならす",
            Self::Level => "平坦化",
            Self::Rock => "岩肌",
            Self::Soil => "土",
            Self::Grass => "草地",
            Self::Restore => "復元",
            Self::Road => "道",
            Self::River => "川",
        }
    }
    pub fn draw(
        self,
        cook: &TerrainCook,
        layer: u64,
        points: &[[f32; 2]],
        radius: f32,
        power: f32,
    ) -> Result<TerrainOperation> {
        let l = cook
            .document()
            .layers
            .iter()
            .find(|l| l.id == layer)
            .ok_or("編集する層を選択してください")?;
        if l.locked || !l.enabled {
            return Err("この層は非表示またはロック中です".into());
        }
        let id = l
            .strokes
            .iter()
            .map(|s| s.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("ストロークが多すぎます")?;
        let line = matches!(self, Self::Road | Self::River);
        if points.len() < if line { 2 } else { 1 } {
            return Err("始点から終点までドラッグしてください".into());
        }
        let height = |p| cook.surface().height(p).ok_or("地形の外です");
        let effect = match self {
            Self::Raise => TerrainEffect::Raise { metres: power },
            Self::Lower => TerrainEffect::Lower { metres: power },
            Self::Smooth => TerrainEffect::Smooth,
            Self::Level => TerrainEffect::Flatten {
                elevation: height(points[0])?,
            },
            Self::Restore => TerrainEffect::Restore,
            Self::Rock => TerrainEffect::Paint {
                material: [255, 0, 0, 0],
            },
            Self::Grass => TerrainEffect::Paint {
                material: [0, 0, 255, 0],
            },
            Self::Soil => TerrainEffect::Paint {
                material: [0, 220, 0, 35],
            },
            Self::Road => {
                let first = height(points[0])?;
                let last = height(*points.last().unwrap())?;
                let elevations = (0..points.len())
                    .map(|i| first + (last - first) * i as f32 / (points.len() - 1) as f32)
                    .collect();
                TerrainEffect::Road { elevations }
            }
            Self::River => {
                let mut levels = Vec::with_capacity(points.len());
                let mut h = f32::MAX;
                for p in points {
                    h = h.min(height(*p)? - 0.04);
                    levels.push(h);
                }
                TerrainEffect::River {
                    levels,
                    depth: power,
                    speed: 0.84,
                }
            }
        };
        let area = BrushPath {
            points: points.to_vec(),
            radius,
            core: if line { 0.42 } else { 0.12 },
            spline: line,
        };
        Ok(TerrainOperation::Draw {
            layer,
            stroke: TerrainStroke { id, area, effect },
        })
    }
}

/// A new broad phase is prepared before switching. Meshes outside the dirty
/// set share their existing BVHs, including during a proposal preview.
pub struct Ground {
    parts: Vec<PreparedStaticMesh>,
    world: PhysicsWorld,
    motor: CapsuleMotor,
}

impl Ground {
    pub fn build(
        surface: &TerrainSnapshot,
        previous: Option<(&Self, &TerrainChangeSet)>,
    ) -> Result<Self> {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let grid = surface.grid();
        let mut parts = Vec::with_capacity(grid.tile_count());
        for (index, id) in grid.tiles().enumerate() {
            let part = match previous {
                Some((old, delta)) if !delta.collision.contains(&id) => old.parts[index].clone(),
                _ => PreparedStaticMesh::from_grid(&surface.mesh(id)?)?,
            };
            part.install(&mut world)?;
            parts.push(part);
        }
        world.synchronize();
        let motor = CapsuleMotor::new(0.26, 1.74, 0.28, 0.91, 0.23)?;
        Ok(Self {
            parts,
            world,
            motor,
        })
    }

    pub fn ray(&self, eye: Vec3, delta: Vec3) -> Option<Vec3> {
        self.world.ray(eye, delta, Bodies::Fixed).map(|h| h.point)
    }
    pub fn feet(&self, [x, z]: [f32; 2]) -> Result<Vec3> {
        Ok(self
            .ray(Vec3::new(x, 256., z), -Vec3::Y * 512.)
            .ok_or("no ground at walk start")?
            + Vec3::Y * 0.02)
    }
    pub fn walk(&self, feet: Vec3, step: Vec3) -> Vec3 {
        feet + self
            .motor
            .resolve(&self.world, feet, step - Vec3::Y * 0.055, Bodies::Fixed)
            .translation
    }
}

pub const STEP: u16 = 30;
pub fn water(cook: &TerrainCook) -> Result<TerrainWater> {
    let base = Digest::of(&serde_json::to_vec(cook.document())?);
    Ok(TerrainWater::new(
        cook.hydrology().ok_or("the lab requires drainage")?.clone(),
        base.to_bytes(),
        0,
        STEP,
    )?)
}

/// Choose the nearest two distinct depressions for level, reflecting sheets.
/// All basins also feed the full-resolution wet-surface material. Re-evaluate
/// after every drainage change, including user-made pits.
pub fn reflecting_pools(cook: &TerrainCook) -> [Option<usize>; 2] {
    let mut chosen = [None; 2];
    let Some(map) = cook.hydrology() else {
        return chosen;
    };
    for (j, [x, z]) in [[-5., 3.], [-5., -5.]].into_iter().enumerate() {
        let mut best = f32::INFINITY;
        for (k, c) in map.cells().iter().enumerate() {
            let Some(id) = c.basin else { continue };
            if c.river_depth > 0.
                || c.spill_m - c.elevation < 0.002
                || chosen[..j]
                    .iter()
                    .flatten()
                    .any(|&i: &usize| map.cells()[i].basin == Some(id))
            {
                continue;
            }
            let [u, v] = map.center(k);
            let d = (x - u).powi(2) + (z - v).powi(2);
            if d < best {
                chosen[j] = Some(k);
                best = d;
            }
        }
        if let Some(k) = chosen[j] {
            let cells = map.cells();
            // Sample at a deepest point to cover the entire filling phase.
            chosen[j] = (0..cells.len())
                .filter(|&i| cells[i].basin == cells[k].basin)
                .min_by(|&a, &b| cells[a].elevation.total_cmp(&cells[b].elevation));
        }
    }
    chosen
}

pub fn weather(rain: f32, wind: f32) -> Weather {
    let wet = (rain / 25.).min(1.);
    Weather {
        temperature_c: 22. - 6. * wet,
        humidity: 0.37 + 0.58 * wet,
        cloud_cover: 0.32 + 0.61 * wet,
        rain_mm_h: rain,
        cloud_base_m: 76.,
        cloud_depth_m: 42.,
        extinction_per_m: 0.00185 + 0.0023 * wet,
        wind: Vec2::new(wind, wind * 0.2),
        gust_mps: wind.abs() * 0.4,
        turbulence_mps: wind.abs() * 0.25,
        ..Weather::default()
    }
}

pub fn timeline(storm: bool) -> Result<Environment> {
    let keys = [
        (0, 0., 1.),
        (13, 0., 1.),
        (39, 8., 2.),
        (76, 90., 5.),
        (129, 90., 5.),
        (160, 0., 2.),
        (240, 0., 1.),
    ]
    .map(|(frame, rain, wind)| Keyframe {
        at: frame * STEP as u64 * SECOND,
        weather: if storm {
            weather(rain, wind)
        } else {
            weather(0., 1.)
        },
    });
    let rain = Environment::new(Default::default(), keys)?;
    if !storm {
        return Ok(rain);
    }
    // A continuous cloud front moves independently of the rain keys.
    // Incoming and outgoing sunlight must not stop and restart at every
    // precipitation keyframe. Sample both tracks onto the same tick lattice.
    let front = (0..=240)
        .map(|frame| {
            let at = frame * STEP as u64 * SECOND;
            let cover = (frame as f32 / 76.)
                .min((240 - frame) as f32 / 120.)
                .min(1.);
            let weather = Weather {
                cloud_cover: 0.45 + 0.48 * cover,
                ..rain.snapshot(instant(frame, at)).background
            };
            Keyframe { at, weather }
        })
        .collect::<Vec<_>>();
    Ok(Environment::new(Default::default(), front)?)
}

pub fn instant(frame: u64, weather_time: u64) -> Time {
    Time {
        solar: (9 * 3600 + 45 * 60) * SECOND,
        weather: weather_time,
        wind: frame * SECOND / 60,
    }
}

/// The last 80 ticks compress the dry-down period, leaving the real weather
/// and film evolution independent of presentation frame time.
pub fn advance(water: &mut TerrainWater, env: &Environment, frame: u64) -> Result<Snapshot> {
    let at = water.time() + u64::from(STEP) * SECOND;
    let snapshot = env.snapshot(instant(frame, at));
    if frame >= 160 && snapshot.background.rain_mm_h == 0. {
        let age = (frame - 160) as f32;
        water.step(RainFlux {
            rain_mm_h: 0.,
            evaporation_mm_h: (age * age * 0.4).min(1800.),
        })?;
    } else {
        water.advance(&snapshot)?;
    }
    Ok(snapshot)
}
