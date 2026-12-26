//! Standard camera view with lighting and pre-exposure controls.
pub use sashiko_renderer::view::{IDENTITY, Matrix4, ViewId, ViewImages, multiply};
pub type CameraView = sashiko_renderer::view::CameraView<crate::pbr::ViewInput>;
