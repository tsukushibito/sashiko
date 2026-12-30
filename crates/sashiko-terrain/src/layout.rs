//! World-space project data shared by editing, publication and the game.
use crate::TerrainGrid;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
mod block;
pub use block::{BlockFinish, TerrainBlock};
mod surround;
#[cfg(test)]
mod tests;
pub use surround::{TerrainRing, TerrainSurround};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TerrainLayout {
    pub start: Option<[f32; 2]>,
    pub cameras: Vec<CameraSite>,
    /// Geographic site and fair-weather conditions for an authored view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daylight: Option<Daylight>,
    pub probes: Option<ProbeSite>,
    pub rocks: Vec<Boulder>,
    /// Fixed world-space solids, e.g. bridge decks and simple buildings.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<TerrainBlock>,
    /// Named centrelines on the finished ground. Preserve the cooked curves
    /// for route following and for dressing both margins of a track.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tracks: BTreeMap<String, GroundTrack>,
    /// Bounded area of detailed bed load and local flow around solid rocks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<StreamReach>,
    /// Optional low-resolution terrain outside the simulation grid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surround: Option<TerrainSurround>,
    pub plants: Vec<Plant>,
    /// A tree instanced with its own materials and local bark.
    /// Other plants share the static terrain atlas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grove: Option<TreeGrove>,
    /// Instanced woodland prototypes, keyed by tree asset. Different
    /// seeds can share a single material bank. A zero trunk here denotes
    /// a passable shrub. It still has wood and foliage in the renderer.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub woodland: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meadow: Option<crate::Meadow>,
}

/// The half width includes the worn shoulders. A cart track has two
/// wheel grooves, while a footpath wears down the centre.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundTrack {
    pub path: Vec<[f32; 2]>,
    pub radius: f32,
    pub cart: bool,
}

impl GroundTrack {
    /// Squared distance to the centre line, including the end caps.
    pub fn distance_squared(&self, p: [f32; 2]) -> f32 {
        crate::meadow::path_distance_squared(&self.path, p)
    }

    /// Matched by the wheel cuts in the detailed collision surface.
    pub fn wheel_offset(radius: f32) -> f32 {
        (radius * 0.39).min(0.82)
    }
}

/// World-space detail window. The actual water sheet sets the wet limits.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamReach {
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub seed: u32,
}

impl StreamReach {
    /// Signed distance to the nearest side within the window.
    pub fn margin(self, [x, z]: [f32; 2]) -> f32 {
        (x - self.min[0])
            .min(self.max[0] - x)
            .min(z - self.min[1])
            .min(self.max[1] - z)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeGrove {
    pub asset: String,
    /// Horizontal collision rings in tree-local metres: x, y, z, radius.
    /// Shared by all instances, including in a renderer-free simulation.
    pub stem: Vec<[f32; 4]>,
}

impl TreeGrove {
    /// Embed the root flare in the terrain, in unscaled metres.
    pub const INSET: f32 = 0.02;

    /// Seat the rigid root flare on the downhill side of the actual ground
    /// triangles. The collision sweep, shadows, GI and colour must agree.
    /// Small irregularities are already covered by the buried root tips.
    pub fn foundation(terrain: &crate::TerrainDetail, tree: &Plant) -> Option<f32> {
        let [x, z] = tree.xz;
        let radius = tree.trunk * tree.scale;
        if !radius.is_finite() || radius <= 0. || tree.scale <= 0. {
            return None;
        }
        let y = terrain.height(tree.xz)?;
        let mut low = y;
        for i in 0..8 {
            let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            if let Some(h) = terrain.height([x + 1.72 * radius * c, z + 1.72 * radius * s]) {
                low = low.min(h);
            }
        }
        // Keep a visible buttress even when a sample falls off a ledge.
        let drop = (y - low - 0.11 * radius).clamp(0., 1.65 * radius);
        Some(y - drop - Self::INSET * tree.scale)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraSite {
    pub eye: [f32; 3],
    pub target: [f32; 3],
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Daylight {
    pub latitude_deg: f32,
    /// North rotates from -Z towards +X.
    pub north_deg: f32,
    /// One-based day of the solar year.
    pub day: u16,
    pub minute: u16,
    pub cloud_cover: f32,
    pub cloud_base_m: f32,
    /// Thickness of the participating cloud slab.
    pub cloud_depth_m: f32,
    /// Vertical optical thickness of the full-density cloud slab before rain.
    pub cloud_optical_depth: f32,
    /// Prevailing fair-weather wind before gusts. May be overridden by the viewer.
    pub wind_mps: f32,
    pub haze_per_km: f32,
    /// Vertical e-folding distance for mist above local datum.
    pub haze_height_m: f32,
    /// Bias in exposure stops. Does not change the adaptation range.
    pub compensation_ev: f32,
}
impl Daylight {
    pub fn valid(self) -> bool {
        (-90.0..=90.).contains(&self.latitude_deg)
            && self.north_deg.is_finite()
            && (1..=365).contains(&self.day)
            && self.minute < 1440
            && (0.0..=1.).contains(&self.cloud_cover)
            && (1.0..=20000.).contains(&self.cloud_base_m)
            && (1.0..=20000.).contains(&self.cloud_depth_m)
            && (0.0..=128.).contains(&self.cloud_optical_depth)
            && (0.0..=15.).contains(&self.wind_mps)
            && (0.0..=100.).contains(&self.haze_per_km)
            && (1.0..=10000.).contains(&self.haze_height_m)
            && (-4.0..=4.).contains(&self.compensation_ev)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeSite {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub counts: [u32; 3],
    pub updates: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boulder {
    pub xz: [f32; 2],
    pub yaw: f32,
    pub size: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plant {
    pub id: u64,
    pub asset: String,
    pub xz: [f32; 2],
    pub yaw: f32,
    pub scale: f32,
    /// Radius at unit scale in metres. Herbaceous instances have no trunk.
    pub trunk: f32,
}
impl TerrainLayout {
    pub const GROVE_CAPACITY: usize = 128;
    /// Keep the previous limit for vegetation baked into static pages.
    /// Instanced meshes and their materials are shared across placements.
    pub const PLANT_CAPACITY: usize = 12_288;
    pub const STATIC_CAPACITY: usize = 4_096;
    pub const WOODLAND_TYPES: usize = 16;

    pub fn empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn spawn(&self, g: TerrainGrid) -> [f32; 2] {
        let [a, b] = g.bounds();
        self.start.unwrap_or([
            (a[0] + b[0]) * 0.5 - 4.5_f32.min((b[0] - a[0]) * 0.25),
            (a[1] + b[1]) * 0.5,
        ])
    }
    pub fn validate(&self, g: TerrainGrid) -> Result<(), &'static str> {
        if self.daylight.is_some_and(|site| !site.valid()) {
            return Err("invalid landscape daylight");
        }
        if let Some(m) = &self.meadow {
            m.validate(g)?;
        }
        if !g.contains(self.spawn(g))
            || self.cameras.len() > 64
            || self.cameras.iter().any(|c| {
                !c.eye.iter().chain(&c.target).all(|x| x.is_finite())
                    || (c.eye[0] - c.target[0]).hypot(c.eye[2] - c.target[2]) < 0.0001
            })
        {
            return Err("invalid landscape camera or spawn");
        }
        if let Some(p) = self.probes
            && ((0..3).any(|i| {
                !p.min[i].is_finite()
                    || !p.max[i].is_finite()
                    || p.max[i] <= p.min[i]
                    || !(2..=256).contains(&p.counts[i])
            }) || p.counts.iter().product::<u32>() > 65535
                || !(1..=p.counts.iter().product()).contains(&p.updates))
        {
            return Err("invalid landscape probe volume");
        }
        if self.rocks.len() > 1024
            || self.rocks.iter().any(|r| {
                !g.contains(r.xz)
                    || !r.yaw.is_finite()
                    || !r.size.iter().all(|v| (0.02..=32.).contains(v))
            })
        {
            return Err("invalid rock placement");
        }
        self.validate_scenery(g)?;
        let mut ids = BTreeSet::new();
        if self.plants.len() > Self::PLANT_CAPACITY
            || self
                .plants
                .iter()
                .filter(|p| !self.woodland.contains_key(&p.asset))
                .count()
                > Self::STATIC_CAPACITY
            || self.plants.iter().any(|p| {
                !ids.insert(p.id)
                    || p.id == 0
                    || !g.contains(p.xz)
                    || !p.yaw.is_finite()
                    || !(0.02..=10.).contains(&p.scale)
                    || !(0.0..=3.).contains(&p.trunk)
                    || !valid_asset_id(&p.asset)
            })
        {
            return Err("invalid vegetation placement or capacity");
        }
        if self.woodland.len() > Self::WOODLAND_TYPES
            || self.woodland.iter().any(|(id, bank)| {
                !valid_asset_id(id)
                    || !valid_asset_id(bank)
                    || self.grove.as_ref().is_some_and(|g| &g.asset == id)
                    || !self.plants.iter().any(|p| &p.asset == id)
            })
        {
            return Err("invalid or unused woodland prototype");
        }
        if let Some(grove) = &self.grove {
            let rings = &grove.stem;
            if !(2..=64).contains(&rings.len())
                || rings[0][1] != 0.
                || rings.windows(2).any(|p| p[1][1] - p[0][1] < 0.01)
                || rings.iter().any(|&[x, y, z, r]| {
                    !(-128.0..128.).contains(&x)
                        || !(-128.0..128.).contains(&z)
                        || !(0.0..128.).contains(&y)
                        || !(0.001..=8.).contains(&r)
                })
            {
                return Err("invalid grove stem profile");
            }
            let mut count = 0;
            for p in self.plants.iter().filter(|p| p.asset == grove.asset) {
                if p.trunk == 0. {
                    return Err("grove instances require a trunk");
                }
                count += 1;
            }
            if !(1..=Self::GROVE_CAPACITY).contains(&count) {
                return Err("missing grove instances or too many trees");
            }
        }
        Ok(())
    }

    pub fn validate_scenery(&self, g: TerrainGrid) -> Result<(), &'static str> {
        let mut knots = 0;
        let mut metres = 0.;
        for (id, track) in &self.tracks {
            knots += track.path.len();
            if !valid_asset_id(id)
                || !(0.1..=8.).contains(&track.radius)
                || track.path.len() < 2
                || knots > 8192
                || !track.path.iter().all(|&p| g.contains(p))
            {
                return Err("invalid ground track");
            }
            for segment in track.path.windows(2) {
                let [[x, z], [a, b]] = [segment[0], segment[1]];
                let length = (x - a).hypot(z - b);
                metres += length;
                if length < 0.001 || metres > 8192. {
                    return Err("degenerate or excessive ground track");
                }
            }
        }
        if self.surround.as_ref().is_some_and(|s| !s.valid()) {
            return Err("invalid outer terrain rings");
        }
        if let Some(r) = self.stream
            && (!g.contains(r.min)
                || !g.contains(r.max)
                || !(0..2).all(|i| (1.0..=96.0).contains(&(r.max[i] - r.min[i]))))
        {
            return Err("invalid detailed stream extent");
        }
        if self.blocks.len() > TerrainBlock::LIMIT || !self.blocks.iter().all(|b| b.valid(g)) {
            return Err("invalid solid placement or capacity");
        }
        Ok(())
    }
}
pub fn valid_asset_id(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}
