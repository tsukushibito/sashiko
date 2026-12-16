//! Camera identity, projection and graph-local output shared by drawing techniques.
use crate::pbr::ViewInput;
use sashiko_renderer_core::graph::ImageHandle;

/// Stable application identity. Register at camera creation and remove at destruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ViewId(pub u64);

#[derive(Clone, Copy)]
pub struct CameraView {
    pub id: ViewId,
    pub extent: [u32; 2],
    pub camera: ViewInput,
}

/// Graph-local scene-linear Rec.709, single-sample RGBA16F and optional D32.
#[derive(Clone, Copy)]
pub struct ViewImages {
    pub color: ImageHandle,
    pub depth: Option<ImageHandle>,
}
