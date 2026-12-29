//! Geometry shared by independently prepared camera pipelines.
use sashiko_renderer_core::graph::GraphError;
mod culling;
mod proxy;
mod transform;
mod vertex;
pub use culling::{CascadeClip, Frustum, ViewCulling};
pub use proxy::{ShadowCapsule, ShadowProxy};
pub use transform::{AtlasTile, ShadowTransformKey, TRANSFORM_BYTES, Transform};
pub use vertex::SurfaceVertex;

/// Finite world-space bounds enclosing scene geometry. Flat and point-sized
/// bounds are permitted.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    min: [f32; 3],
    max: [f32; 3],
}

impl Bounds {
    pub fn new(min: [f32; 3], max: [f32; 3]) -> Result<Self, GraphError> {
        if min
            .into_iter()
            .zip(max)
            .any(|(a, b)| !a.is_finite() || !b.is_finite() || a > b)
        {
            return Err(GraphError::invalid_input("invalid scene bounds"));
        }
        Ok(Self { min, max })
    }

    pub fn min(self) -> [f32; 3] {
        self.min
    }

    pub fn max(self) -> [f32; 3] {
        self.max
    }

    /// Midpoint of the finite AABB, including bounds near the limits of f32.
    pub fn center(self) -> [f32; 3] {
        std::array::from_fn(|i| self.min[i].midpoint(self.max[i]))
    }

    pub fn corners(self) -> [[f64; 3]; 8] {
        std::array::from_fn(|index| {
            std::array::from_fn(|axis| {
                f64::from(if index & (1 << axis) == 0 {
                    self.min[axis]
                } else {
                    self.max[axis]
                })
            })
        })
    }
}
