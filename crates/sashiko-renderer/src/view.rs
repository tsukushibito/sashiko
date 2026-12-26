//! Camera identity, projection and graph-local output shared by drawing techniques.
use crate::camera::Camera;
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

pub fn multiply(a: Matrix4, b: Matrix4) -> Matrix4 {
    std::array::from_fn(|col| {
        std::array::from_fn(|row| (0..4).map(|k| a[k][row] * b[col][k]).sum())
    })
}

/// Stable application identity. Register at camera creation and remove at destruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ViewId(pub u64);

#[derive(Clone, Copy)]
pub struct CameraView<C = Camera> {
    pub id: ViewId,
    pub extent: [u32; 2],
    pub camera: C,
}

/// Graph-local linear Rec.709, single-sample RGBA16F and optional D32.
/// The pipeline specifies whether color is scene-referred (apply a tone
/// curve) or already display-referred (only the output encoding remains).
#[derive(Clone, Copy)]
pub struct ViewImages {
    pub color: ImageHandle,
    pub depth: Option<ImageHandle>,
}
