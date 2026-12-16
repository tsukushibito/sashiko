//! Seeded, offline growth of trees and ground cover. Positions are in metres, Y up.
//!
//! The generator owns no GPU resources. A skeleton is immutable after growth and
//! can be meshed repeatedly without replaying the simulation.
//!
//! ```
//! use sashiko_vegetation::tree::{Design, Habitat, build_asset, grow};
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
//! use sashiko_vegetation::herb::{HerbKind, build_asset, grow};
//!
//! let mut d = HerbKind::Fern.design()?;
//! d.patch = true;
//! let patch = build_asset(&grow(&d)?)?;
//! assert!(patch.shadow.is_some());
//! # Ok::<(), sashiko_vegetation::Error>(())
//! ```
pub mod cook;
pub mod cooked;
mod geometry;
pub mod herb;
pub mod tree;

pub use geometry::{Mesh, Vertex};
pub use sashiko_math::Vec3;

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
fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn unit(seed: u64, stream: u64) -> f32 {
    (mix(seed ^ stream.wrapping_mul(0x9e3779b97f4a7c15)) >> 40) as f32 / 16777216.
}
