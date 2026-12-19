//! Offline preparation of shared immutable terrain snapshots.
use sashiko_terrain::{TerrainGrid, TerrainSample, TerrainSnapshot, TerrainTile, TileId};
use serde::{Deserialize, Serialize};
use std::{io, sync::Arc};
mod document;
mod edit;
mod evaluate;
#[cfg(test)]
mod tests;
pub use document::*;
pub use edit::*;
pub use evaluate::{TerrainCook, TerrainUpdate};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
