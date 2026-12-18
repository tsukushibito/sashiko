//! Portable material authoring, optimization and reference evaluation.
//! The graph describes surface response in linear Rec.709. Texture decoding is
//! provided by the caller, so neither asset storage nor a GPU is required.
#![forbid(unsafe_code)]

mod graph;
mod input;
mod lod;
mod lower;
mod reference;
mod standard;

pub use graph::*;
pub use input::*;
pub use lod::*;
pub use lower::*;
pub use reference::*;
pub use standard::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialError(pub String);

impl std::fmt::Display for MaterialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for MaterialError {}
impl From<serde_json::Error> for MaterialError {
    fn from(e: serde_json::Error) -> Self {
        Self(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, MaterialError>;
fn reject<T>(reason: impl Into<String>) -> Result<T> {
    Err(MaterialError(reason.into()))
}
