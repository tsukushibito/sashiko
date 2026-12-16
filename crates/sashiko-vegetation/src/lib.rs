//! Seeded, offline growth of trees and ground cover. Positions are in metres, Y up.
//!
//! The generator owns no GPU resources. A skeleton is immutable after growth and
//! can be meshed repeatedly without replaying the simulation.
//!
//! ```
//! use sashiko_vegetation::{Design, Habitat, build_asset, grow};
//!
//! let mut d = Design::preset("keyaki")?;
//! d.growth.seed = 103;
//! d.environment.habitat = Habitat::Edge;
//! let tree = grow(&d)?;
//! let model = build_asset(&tree)?;
//! assert_eq!(tree.axes().len(), tree.segments().len());
//! assert!(!model.lods[0].wood.indices.is_empty());
//! # Ok::<(), sashiko_vegetation::Error>(())
//! ```
//!
//! ```
//! use sashiko_vegetation::{HerbKind, build_herb_asset, grow_herb};
//!
//! let mut d = HerbKind::Fern.design()?;
//! d.patch = true;
//! let patch = build_herb_asset(&grow_herb(&d)?)?;
//! assert!(patch.shadow.is_some());
//! # Ok::<(), sashiko_vegetation::Error>(())
//! ```
pub mod cooked;
mod growth;
pub mod herb;
pub use herb::{HerbAsset, HerbDesign, HerbKind, HerbSkeleton, build_herb_asset, grow_herb};
mod light;
mod mesh;
pub use mesh::*;
mod preset;
mod stand;
pub use growth::{grow, grow_with_cancel};
pub use stand::SugiStand;

pub use preset::*;
pub use sashiko_math::Vec3;
use serde::{Deserialize, Serialize};

/// Bump when the same document produces a different asset.
pub const GENERATOR_VERSION: u32 = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    UnknownPreset,
    Invalid(&'static str),
    Capacity(&'static str),
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownPreset => f.write_str("unknown vegetation preset"),
            Self::Invalid(field) => write!(f, "invalid vegetation input: {field}"),
            Self::Capacity(resource) => write!(f, "vegetation limit reached: {resource}"),
            Self::Cancelled => f.write_str("growth cancelled"),
        }
    }
}
impl std::error::Error for Error {}

/// Independent streams indexed by bud identity. Culling one limb never shifts
/// the random sequence of a sibling.
pub fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

pub(crate) fn unit(seed: u64, stream: u64) -> f32 {
    (mix(seed ^ stream.wrapping_mul(0x9e3779b97f4a7c15)) >> 40) as f32 / 16777216.
}

/// A bud at the end of a yearly growth segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Bud {
    Growing,
    Dormant,
    Spent,
    Dead,
}

/// One internode. The root starts at the origin. All other starts are
/// the tip of an earlier segment and share its position exactly.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Segment {
    pub parent: Option<usize>,
    pub tip: Vec3,
    pub radius: f32,
    pub order: u8,
    pub year: u16,
    pub bud: Bud,
    pub exposure: f32,
    pub id: u64,
}

impl Segment {
    fn start(&self, segments: &[Segment]) -> Vec3 {
        self.parent.map_or(Vec3::ZERO, |i| segments[i].tip)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeSkeleton {
    segments: std::sync::Arc<[Segment]>,
    species: SpeciesPreset,
    config: GrowthConfig,
}

impl TreeSkeleton {
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }
    pub fn species(&self) -> &SpeciesPreset {
        &self.species
    }
    pub fn config(&self) -> GrowthConfig {
        self.config
    }
    /// Iterate over (base, segment) pairs in parent-before-child order.
    pub fn axes(&self) -> impl ExactSizeIterator<Item = (Vec3, &Segment)> {
        self.segments.iter().map(|s| (self.start(s), s))
    }

    fn start(&self, segment: &Segment) -> Vec3 {
        segment.start(&self.segments)
    }
}

/// One saved design shared between the editor and batch generation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Design {
    pub version: u32,
    pub species: SpeciesPreset,
    pub environment: GrowthEnvironment,
    pub growth: GrowthConfig,
}

impl Design {
    /// Load an editable embedded [preset](Preset) by its configuration key.
    pub fn preset(name: &str) -> Result<Self, Error> {
        if let Some(stand) = SugiStand::ALL.into_iter().find(|s| s.name() == name) {
            return stand.design();
        }
        Preset::find(name).ok_or(Error::UnknownPreset)?.design()
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.version != 1 {
            return Err(Error::Invalid("version"));
        }
        self.species.validate()?;
        self.environment.validate()?;
        self.growth.validate()
    }
}
