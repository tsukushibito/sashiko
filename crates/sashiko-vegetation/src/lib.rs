//! Cooked vegetation catalogs, mesh formats and runtime forest selection.
pub mod cooked;
#[cfg(feature = "renderer")]
pub mod forest;
mod geometry;
pub mod grass;
pub mod herb;
pub mod model;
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
