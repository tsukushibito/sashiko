//! World-space project data shared by editing, publication and the game.
use crate::TerrainGrid;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TerrainLayout {
    pub start: Option<[f32; 2]>,
    pub cameras: Vec<CameraSite>,
    pub probes: Option<ProbeSite>,
    pub rocks: Vec<Boulder>,
    pub plants: Vec<Plant>,
    /// A tree instanced with its own materials and local bark.
    /// Other plants share the static terrain atlas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grove: Option<TreeGrove>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meadow: Option<crate::Meadow>,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraSite {
    pub eye: [f32; 3],
    pub target: [f32; 3],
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
        let mut ids = BTreeSet::new();
        if self.plants.len() > 4096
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
}
pub fn valid_asset_id(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}
