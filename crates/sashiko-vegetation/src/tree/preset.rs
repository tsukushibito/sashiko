use super::Design;
use crate::{Error, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Five evenly spaced samples. Linear interpolation cannot overshoot the bounds.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub struct Curve(pub [f32; 5]);

impl Curve {
    pub fn at(self, t: f32) -> f32 {
        let x = t.clamp(0., 1.) * 4.;
        let i = (x as usize).min(3);
        self.0[i] + (self.0[i + 1] - self.0[i]) * (x - i as f32)
    }
}

/// Transfer the smooth surface of a branch, the whole crown or both to leaf cards.
/// Face retains the actual sheet normals as a reference for lighting comparisons.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LeafNormals {
    Face,
    Branch,
    Crown,
    #[default]
    Hybrid,
}

impl LeafNormals {
    pub const ALL: [Self; 4] = [Self::Face, Self::Branch, Self::Crown, Self::Hybrid];

    pub fn name(self) -> &'static str {
        match self {
            Self::Face => "face",
            Self::Branch => "branch",
            Self::Crown => "crown",
            Self::Hybrid => "hybrid",
        }
    }
}

/// Preserve the pipe model, or fit a measured bole above breast height
/// while keeping branch growth independent of the taper.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StemForm {
    #[default]
    Pipe,
    Sugi,
}

/// Biological controls are artistic approximations, not forestry estimates.
/// Curves run from germination to maturity and hold their final value after it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SpeciesPreset {
    pub name: String,
    pub material: String,
    pub maturity: u16,
    pub extension_m: Curve,
    pub apical_control: Curve,
    pub lateral_buds: u8,
    pub first_branch: u16,
    pub divergence_deg: f32,
    pub angle_deg: f32,
    pub ramification: f32,
    pub lateral_scale: f32,
    pub crookedness: f32,
    pub phototropism: f32,
    pub gravitropism: f32,
    pub flexibility: f32,
    pub shade_tolerance: f32,
    pub twig_radius_m: f32,
    pub leaf_span_m: f32,
    pub leaf_density: f32,
    #[serde(default)]
    pub leaf_normals: LeafNormals,
    #[serde(default)]
    pub stem_form: StemForm,
    pub bark_tile_m: f32,
}

/// Inclusive authoring ranges shared by validation and interactive controls.
pub mod limits {
    pub const MATURITY: [f32; 2] = [2., 120.];
    pub const FIRST_BRANCH: [f32; 2] = [1., 120.];
    pub const LATERAL_BUDS: [f32; 2] = [1., 8.];
    pub const EXTENSION_M: [f32; 2] = [0.05, 2.];
    pub const APICAL_CONTROL: [f32; 2] = [0., 1.];
    pub const DIVERGENCE_DEG: [f32; 2] = [0., 360.];
    pub const ANGLE_DEG: [f32; 2] = [10., 110.];
    pub const LATERAL_SCALE: [f32; 2] = [0.2, 1.];
    pub const RAMIFICATION: [f32; 2] = [0., 1.];
    pub const CROOKEDNESS: [f32; 2] = [0., 0.8];
    pub const PHOTOTROPISM: [f32; 2] = [0., 1.];
    pub const GRAVITROPISM: [f32; 2] = [-0.6, 0.6];
    pub const FLEXIBILITY: [f32; 2] = [0., 1.];
    pub const SHADE_TOLERANCE: [f32; 2] = [0., 1.];
    pub const TWIG_RADIUS_M: [f32; 2] = [0.002, 0.025];
    pub const LEAF_SPAN_M: [f32; 2] = [0.08, 2.];
    pub const LEAF_DENSITY: [f32; 2] = [0.1, 4.];
    pub const BARK_TILE_M: [f32; 2] = [0.1, 4.];
    pub const NEIGHBOUR_DISTANCE_M: [f32; 2] = [1., 100.];
    pub const AGE: [f32; 2] = [1., 120.];
    pub const VOXEL_M: [f32; 2] = [0.12, 2.];
}

fn bounded(name: &'static str, value: f32, [lo, hi]: [f32; 2]) -> Result<(), Error> {
    if (lo..=hi).contains(&value) {
        Ok(())
    } else {
        Err(Error::Invalid(name))
    }
}

impl SpeciesPreset {
    pub fn validate(&self) -> Result<(), Error> {
        if self.name.trim().is_empty() || self.name.len() > 128 {
            return Err(Error::Invalid("name"));
        }
        if self.material.is_empty()
            || self.material.len() > 64
            || !self
                .material
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(Error::Invalid("material"));
        }
        bounded("maturity", self.maturity as f32, limits::MATURITY)?;
        bounded(
            "first_branch",
            self.first_branch as f32,
            limits::FIRST_BRANCH,
        )?;
        bounded(
            "lateral_buds",
            self.lateral_buds as f32,
            limits::LATERAL_BUDS,
        )?;
        for v in self.extension_m.0 {
            bounded("extension_m", v, limits::EXTENSION_M)?;
        }
        for v in self.apical_control.0 {
            bounded("apical_control", v, limits::APICAL_CONTROL)?;
        }
        bounded(
            "divergence_deg",
            self.divergence_deg,
            limits::DIVERGENCE_DEG,
        )?;
        bounded("angle_deg", self.angle_deg, limits::ANGLE_DEG)?;
        bounded("lateral_scale", self.lateral_scale, limits::LATERAL_SCALE)?;
        bounded("ramification", self.ramification, limits::RAMIFICATION)?;
        bounded("crookedness", self.crookedness, limits::CROOKEDNESS)?;
        bounded("phototropism", self.phototropism, limits::PHOTOTROPISM)?;
        bounded("gravitropism", self.gravitropism, limits::GRAVITROPISM)?;
        bounded("flexibility", self.flexibility, limits::FLEXIBILITY)?;
        bounded(
            "shade_tolerance",
            self.shade_tolerance,
            limits::SHADE_TOLERANCE,
        )?;
        bounded("twig_radius_m", self.twig_radius_m, limits::TWIG_RADIUS_M)?;
        bounded("leaf_span_m", self.leaf_span_m, limits::LEAF_SPAN_M)?;
        bounded("leaf_density", self.leaf_density, limits::LEAF_DENSITY)?;
        bounded("bark_tile_m", self.bark_tile_m, limits::BARK_TILE_M)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Habitat {
    Open,
    Edge,
    Forest,
}

impl Habitat {
    pub const ALL: [Self; 3] = [Self::Open, Self::Edge, Self::Forest];
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Edge => "edge",
            Self::Forest => "forest",
        }
    }
}

/// A fixed spherical obstruction in metres (e.g. a boulder or garden wall).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Obstacle {
    pub center: Vec3,
    pub radius: f32,
}

/// Neighbouring crowns grow with the subject. The open side of an edge is +X.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GrowthEnvironment {
    pub habitat: Habitat,
    pub sun: Vec3,
    pub neighbour_distance_m: f32,
    pub obstacles: Vec<Obstacle>,
}

impl GrowthEnvironment {
    pub fn validate(&self) -> Result<(), Error> {
        bounded("sun", self.sun.length(), [0.01, 100.])?;
        if self.sun.y() <= 0. {
            return Err(Error::Invalid("sun elevation"));
        }
        bounded(
            "neighbour_distance_m",
            self.neighbour_distance_m,
            limits::NEIGHBOUR_DISTANCE_M,
        )?;
        if self.obstacles.len() > 32 {
            return Err(Error::Capacity("obstacles"));
        }
        for o in &self.obstacles {
            bounded("center", o.center.length(), [0., 1000.])?;
            bounded("radius", o.radius, [0.01, 100.])?;
            if o.center.length() <= o.radius {
                return Err(Error::Invalid("root inside obstacle"));
            }
        }
        Ok(())
    }

    pub(super) fn neighbours(&self) -> impl Iterator<Item = Vec3> + '_ {
        (0u32..8).filter_map(|i| {
            let a = i as f32 * TAU / 8.;
            if self.habitat == Habitat::Open || self.habitat == Habitat::Edge && i.abs_diff(4) > 1 {
                None
            } else {
                Some(Vec3::new(a.cos(), 0., a.sin()) * self.neighbour_distance_m)
            }
        })
    }
}

/// Cumulative experiments use identical bud keys and starting conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Simulation {
    Architecture,
    Space,
    Light,
    Full,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GrowthConfig {
    pub seed: u64,
    pub age: u16,
    pub voxel_m: f32,
    pub max_segments: usize,
    pub simulation: Simulation,
}

impl GrowthConfig {
    pub fn validate(self) -> Result<(), Error> {
        bounded("age", self.age as f32, limits::AGE)?;
        bounded("voxel_m", self.voxel_m, limits::VOXEL_M)?;
        if !(1..=65_536).contains(&self.max_segments) {
            return Err(Error::Invalid("max_segments"));
        }
        Ok(())
    }
}

/// Built-in starting points for an editable design. This order is also
/// part of the cooked catalog. A custom design need not match a preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Sugi,
    Keyaki,
    Akamatsu,
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::Sugi, Self::Keyaki, Self::Akamatsu];

    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Sugi => "sugi",
            Self::Keyaki => "keyaki",
            Self::Akamatsu => "akamatsu",
        }
    }

    pub fn design(self) -> Result<Design, Error> {
        let source = match self {
            Self::Sugi => include_str!("../../presets/sugi.json"),
            Self::Keyaki => include_str!("../../presets/keyaki.json"),
            Self::Akamatsu => include_str!("../../presets/akamatsu.json"),
        };
        serde_json::from_str(source).map_err(|_| Error::Invalid("bundled preset"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shipped_recipes_and_curve_endpoints() {
        for preset in Preset::ALL {
            let d = preset.design().unwrap();
            d.validate().unwrap();
            assert_eq!(d.species.material, preset.name());
            let c = d.species.extension_m;
            assert_eq!(c.at(-1.), c.0[0]);
            assert!((c.at(2.) - c.0[4]).abs() < 1e-6);
        }
    }

    #[test]
    fn reject_invalid_or_unbounded_inputs() {
        let mut d = Preset::Keyaki.design().unwrap();
        d.species.material = "../unsafe".into();
        assert_eq!(d.validate(), Err(Error::Invalid("material")));
        d.species.material = "sample".into();
        d.growth.voxel_m = f32::NAN;
        assert_eq!(d.validate(), Err(Error::Invalid("voxel_m")));
        d.growth.voxel_m = 0.5;
        d.environment.sun = Vec3::ZERO;
        assert!(d.validate().is_err());
    }
}
