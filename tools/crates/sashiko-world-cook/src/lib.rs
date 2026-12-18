//! Offline world editing, generation and region publication inputs.
use sashiko_asset::{Digest, world::*};
use serde::Serialize;
use std::{io, path::Path};
pub mod biome;
mod cook;
mod editing;
pub mod route;
mod surface;

pub use cook::{WorldSource, cook};
pub use editing::*;

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
