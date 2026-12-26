//! Typed scene contracts and transactional camera recording.
mod contract;
mod driver;
mod scene_pairs;

pub use contract::*;
pub use driver::*;
pub use scene_pairs::{FrameScene, PipelineId};
