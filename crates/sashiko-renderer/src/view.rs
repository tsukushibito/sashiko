//! Camera identity, projection and graph-local output shared by drawing techniques.
use crate::pbr::ViewInput;
use sashiko_renderer_core::graph::ImageHandle;

/// Four columns, each containing four rows. Vectors are column vectors.
/// `clip_from_world * world_from_model` transforms a local vertex to clip space.
pub type Matrix4 = [[f32; 4]; 4];

pub const IDENTITY: Matrix4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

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
