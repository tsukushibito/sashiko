//! Rigid and joint-local proxies for animated meshes.
use sashiko_renderer_core::graph::GraphError;
/// Shadow proxy with endpoints in a common coordinate space. Coincident endpoints define a sphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowCapsule {
    a: [f32; 3],
    b: [f32; 3],
    radius: f32,
}

impl ShadowCapsule {
    pub fn new(a: [f32; 3], b: [f32; 3], radius: f32) -> Result<Self, GraphError> {
        if !radius.is_finite() || radius <= 0.0 || a.into_iter().chain(b).any(|v| !v.is_finite()) {
            return Err(GraphError::invalid_input("invalid indirect shadow capsule"));
        }
        Ok(Self { a, b, radius })
    }

    pub fn endpoints(self) -> [[f32; 3]; 2] {
        [self.a, self.b]
    }
    pub fn radius(self) -> f32 {
        self.radius
    }

    /// A sphere whose six-radius influence contains every proxy's influence.
    pub(crate) fn envelope(capsules: impl Iterator<Item = Self> + Clone) -> Option<Self> {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for c in capsules.clone() {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(c.a[axis]).min(c.b[axis]);
                hi[axis] = hi[axis].max(c.a[axis]).max(c.b[axis]);
            }
        }
        let center = std::array::from_fn(|axis| lo[axis].midpoint(hi[axis]));
        let mut radius = 0.0f64;
        for c in capsules {
            for point in [c.a, c.b] {
                let length = (0..3)
                    .map(|i| (f64::from(point[i]) - f64::from(center[i])).powi(2))
                    .sum::<f64>()
                    .sqrt();
                radius = radius.max(length / 6.0 + f64::from(c.radius));
            }
        }
        // Unknown or unrepresentable bounds retain the whole instance.
        if radius == 0.0 {
            return None;
        }
        Self::new(center, center, (radius as f32).next_up()).ok()
    }

    pub(crate) fn transformed(self, transform: super::Transform) -> Result<Self, GraphError> {
        // sqrt(||A^T A||_infinity) bounds the largest singular value even for shear,
        // and preserves the radius under rotations and uniform scales.
        let rows = transform.model;
        let mut norm = 0.0f64;
        for i in 0..3 {
            let sum = (0..3)
                .map(|j| {
                    rows.iter()
                        .map(|r| f64::from(r[i]) * f64::from(r[j]))
                        .sum::<f64>()
                        .abs()
                })
                .sum();
            norm = norm.max(sum);
        }
        Self::new(
            transform.transform_point(self.a),
            transform.transform_point(self.b),
            (f64::from(self.radius) * norm.sqrt()) as f32,
        )
    }
}

/// A rigid mesh-space capsule, or a bind-pose capsule following one joint
/// of the mesh's final skinning palette.
#[derive(Clone, Copy, Debug)]
pub struct ShadowProxy {
    pub capsule: ShadowCapsule,
    pub joint: Option<u16>,
}
