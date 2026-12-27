//! Browser device and presentation APIs. Use [`crate::runtime::Runtime::from_webgpu_device`]
//! to execute Graphs on the device supplied by [`CanvasTarget`].

pub use crate::backends::webgpu::{CanvasFrame, CanvasTarget};
pub use wgpu;
