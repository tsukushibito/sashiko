//! Offline fitting and reference shading of the runtime surface graph.
#![forbid(unsafe_code)]
use sashiko_material::*;

mod lod;
pub mod mip;
mod reference;
#[cfg(feature = "shader-plan")]
pub mod shader_plan;

pub use lod::PlanLods;
pub use reference::*;

fn reject<T>(reason: impl Into<String>) -> Result<T> {
    Err(MaterialError(reason.into()))
}
