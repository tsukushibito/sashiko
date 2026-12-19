//! Command-line and native front ends for the project-supplied review host.
use sashiko_world_review_core::*;

pub mod cli;
#[cfg(all(feature = "desktop", windows))]
pub mod desktop;
#[cfg(feature = "studio")]
pub mod studio;
pub mod terrain;

fn invalid(message: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.to_string())
}
