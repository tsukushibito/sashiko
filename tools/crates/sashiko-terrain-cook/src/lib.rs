//! Offline preparation of shared immutable terrain snapshots.
use sashiko_terrain::{TerrainGrid, TerrainSample, TerrainSnapshot, TerrainTile, TileId};
use serde::{Deserialize, Serialize};
use std::{io, sync::Arc};
mod bedrock;
pub use bedrock::{BedrockPatch, BedrockSettings};
mod detail;
mod document;
mod edit;
mod erosion;
mod evaluate;
mod geology;
mod grading;
pub use grading::RoadGrading;
pub mod granite;
pub mod heightmap;
pub mod planting;
mod river;
#[cfg(test)]
mod tests;
pub use document::*;
pub use edit::*;
pub use erosion::{Erosion, ErosionReport};
pub use evaluate::{FACE_BUDGET, PreparedTerrain, TerrainCook, TerrainUpdate};
pub use geology::{Geology, Landform, Stamp, StampKind};
pub use river::RiverSettings;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
