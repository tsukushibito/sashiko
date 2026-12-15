//! Versioned local inbox shared by a project CLI and its desktop review surface.
//! The project supplies the world constraints and renderer, never the inbox file.
pub use sashiko::asset::Digest;
pub use sashiko::authoring::review::{ReviewLayer, Viewpoint};
pub use sashiko::authoring::world::Operation;

mod annotation;
pub mod cli;
#[cfg(all(feature = "desktop", windows))]
pub mod desktop;
mod image;
mod impact;
mod inbox;
pub mod landscape;
mod project;
mod publish;
mod render;
pub mod storage;
#[cfg(feature = "studio")]
pub mod studio;
pub mod survey;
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
