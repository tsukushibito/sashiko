//! Versioned local inbox shared by a project CLI and its desktop review surface.
//! The project supplies the world constraints and renderer, never the inbox file.
pub use sashiko_asset::Digest;
pub mod view;
pub use sashiko_world_cook::Operation;
pub use view::{ReviewLayer, Viewpoint};

mod annotation;
#[cfg(feature = "edit-timing")]
pub mod edit_timing;
mod image;
mod impact;
mod inbox;
pub mod landscape;
mod project;
mod publish;
mod render;
#[cfg(not(feature = "edit-timing"))]
pub mod edit_timing {
    #[inline]
    pub fn step(_: &'static str) {}
}
pub mod storage;
pub mod survey;
pub mod terrain;
#[cfg(feature = "terrain-cli")]
pub mod terrain_cli;
pub mod terrain_store;
pub use annotation::{Annotation, Frame, Mark, Metadata, Mode, Note, Subject, Target, Tool, paint};
pub use image::Image;
pub use impact::{Changes, Impact};
pub use inbox::{Data, Decision, FrameRef, Instruction, Proposal, Review, Version};
pub use project::{Project, Report};
pub use render::{Pair, RenderRequest, Scope, Shot};

pub type Result<T> = std::io::Result<T>;
fn invalid(message: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.to_string())
}
fn required(text: &str) -> Result<String> {
    if text.trim().is_empty() {
        Err(invalid("空欄にはできません。"))
    } else {
        Ok(text.trim().to_owned())
    }
}
