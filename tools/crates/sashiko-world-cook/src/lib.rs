//! Offline world editing, generation and region publication inputs.
use sashiko_asset::{Digest, world::*};
use serde::Serialize;
use std::{io, path::Path};
pub mod biome;
mod cook;
mod editing;
pub mod route;
mod sculpt;
mod surface;
pub mod terrain_pages;
pub use sashiko_terrain_cook as terrain;
pub use sculpt::{Brush, Stroke, sculpt};

pub use cook::{WorldSource, cook};
pub use editing::*;

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
