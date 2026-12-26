//! Validated application-owned view and projection data.

use sashiko_renderer_core::graph::GraphError;

/// Keep reconstruction paired with the exact raster matrix. Normalization
/// and subpixel offsets create a fresh matrix, without a stale inverse.
#[derive(Clone, Copy, Debug)]
pub struct ClipMatrix {
    columns: [[f32; 4]; 4],
    inverse: Option<crate::inverse::Inverse>,
}

impl ClipMatrix {
    pub fn columns(&self) -> &[[f32; 4]; 4] {
        &self.columns
    }
    fn new(columns: [[f32; 4]; 4]) -> Self {
        Self {
            columns,
            inverse: None,
        }
    }

    pub fn inverse(&self) -> Result<crate::inverse::Inverse, GraphError> {
        self.inverse
            .map_or_else(|| crate::inverse::Inverse::new(self.columns), Ok)
    }
}

/// How view rays behave in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projection {
    /// A perspective frustum, including asymmetric projections.
    Perspective,
    /// A centered perspective frustum using the stable analytic shadow fit.
    SymmetricPerspective {
        vertical_fov_degrees: f32,
        aspect: f32,
    },
    /// Parallel view rays with linear depth.
    Orthographic,
}

/// The application-owned view used for raster, visibility and lighting.
///
/// Construct a replacement when the application's camera changes. The matrix
/// is column-major and maps world coordinates into the Renderer's top-origin
/// clip space with depth `0..=w`, near at zero, and positive `w` inside the
/// frustum. `forward` points from the eye into the scene. The near and far
/// planes are perpendicular to this direction and lie at the given positive
/// world-space distances from the eye.
///
/// Either camera handedness is accepted.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    matrix: ClipMatrix,
    eye: [f32; 3],
    forward: [f64; 3],
    near_far: [f32; 2],
    shape: Shape,
    projection: Projection,
}

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Symmetric(f64),
    Perspective([[f64; 3]; 4]),
    Orthographic([[f64; 3]; 4]),
}

impl Camera {
    pub fn clip_matrix(self) -> ClipMatrix {
        self.matrix
    }

    /// Original frustum geometry, unaffected by subpixel jitter.
    pub fn shape(self) -> Shape {
        self.shape
    }

    /// Column-major clip-from-world transform supplied by the application.
    pub fn clip_from_world(&self) -> [[f32; 4]; 4] {
        self.matrix.columns
    }

    pub fn with_inverse(mut self) -> Result<Self, GraphError> {
        self.matrix.inverse = Some(self.matrix.inverse()?);
        Ok(self)
    }

    pub fn inverse(&self) -> Result<crate::inverse::Inverse, GraphError> {
        self.matrix.inverse()
    }

    pub fn eye(self) -> [f32; 3] {
        self.eye
    }
    pub fn near_far(self) -> [f32; 2] {
        self.near_far
    }
    pub fn projection(self) -> Projection {
        self.projection
    }
    pub fn forward(self) -> [f64; 3] {
        self.forward
    }
    /// Motion and post effects store linear eye depth as clip W. A
    /// perspective matrix may legally have any positive homogeneous
    /// scale. Remove it once for this view, preserving its frustum.
    pub fn unit_clip_depth(mut self) -> Result<Self, GraphError> {
        if self.projection == Projection::Orthographic {
            return Err(GraphError::invalid_input(
                "temporal reconstruction requires perspective",
            ));
        }
        let normal = std::array::from_fn(|i| f64::from(self.matrix.columns[i][3]));
        let scale = dot(normal, self.forward);
        if (scale - 1.).abs() > f64::from(f32::EPSILON) {
            let mut matrix = self.clip_from_world();
            for value in matrix.as_flattened_mut() {
                *value = (f64::from(*value) / scale) as f32;
                if !value.is_finite() {
                    return Err(invalid_view());
                }
            }
            self.matrix = ClipMatrix::new(matrix);
        }
        Ok(self)
    }

    /// Offset only the raster transform. All subpixel sample centres lie
    /// inside the original frustum, so keep its shape for shadow fitting.
    /// Perspective W, depth and the camera axes are unchanged.
    pub fn jittered(mut self, offset: [f32; 2], extent: [u32; 2]) -> Result<Self, GraphError> {
        let mut matrix = self.clip_from_world();
        for column in &mut matrix {
            for i in 0..2 {
                column[i] += column[3] * 2. * offset[i] / extent[i] as f32;
                if !column[i].is_finite() {
                    return Err(invalid_view());
                }
            }
        }
        self.matrix = ClipMatrix::new(matrix);
        if let Projection::SymmetricPerspective { .. } = self.projection {
            self.projection = Projection::Perspective;
        }
        Ok(self)
    }

    /// Validate the projection and retain the exact FP32 raster matrix.
    ///
    /// Off-axis and oblique *orientations* of the whole view are allowed. The
    /// near/far clip planes remain perpendicular to the view direction.
    pub fn new(
        clip_from_world: [[f32; 4]; 4],
        eye: [f32; 3],
        forward: [f64; 3],
        [near, far]: [f32; 2],
        projection: Projection,
    ) -> Result<Self, GraphError> {
        if !near.is_finite()
            || near <= 0.0
            || !far.is_finite()
            || far <= near
            || clip_from_world
                .as_flattened()
                .iter()
                .chain(&eye)
                .any(|value| !value.is_finite())
        {
            return Err(invalid_view());
        }
        let length = dot(forward, forward).sqrt();
        if !length.is_finite() || length < 1e-12 {
            return Err(invalid_view());
        }
        let forward = forward.map(|component| component / length);
        let eye64 = eye.map(f64::from);
        let [x, y, z, w] = std::array::from_fn(|row| {
            let [a, b, c, d] = clip_from_world.map(|column| f64::from(column[row]));
            Plane {
                normal: [a, b, c],
                constant: d,
            }
        });
        let w_scale = w.slope(forward)?;
        let orthographic = projection == Projection::Orthographic;
        if orthographic {
            if w_scale != 0.0 || w.constant <= 0.0 {
                return Err(invalid_view());
            }
        } else if w_scale <= 0.0 || [x, y, w].into_iter().any(|plane| !plane.contains(eye64)) {
            return Err(invalid_view());
        }
        let near_point = add_scaled(eye64, forward, f64::from(near));
        let far_point = add_scaled(eye64, forward, f64::from(far));
        if z.slope(forward)? <= w_scale
            || !z.contains(near_point)
            || (z.at(far_point) - w.at(far_point)).abs()
                > PROJECTION_ROUNDING * (z.scale(far_point) + w.scale(far_point))
        {
            return Err(invalid_view());
        }

        // Dual basis for solving the clip-X/Y equations within the plane
        // perpendicular to `forward`, including sheared projections. The
        // signed divisor is needed for the inverse under either orientation.
        let right = cross(y.normal, forward);
        let up = cross(forward, x.normal);
        let divisor = dot(x.normal, right);
        if divisor.abs()
            <= PROJECTION_ROUNDING * (dot(x.normal, x.normal) * dot(y.normal, y.normal)).sqrt()
        {
            return Err(invalid_view());
        }
        let shape = match projection {
            Projection::SymmetricPerspective {
                vertical_fov_degrees,
                aspect,
            } => {
                if !vertical_fov_degrees.is_finite()
                    || vertical_fov_degrees <= 0.0
                    || vertical_fov_degrees >= 179.0
                    || !aspect.is_finite()
                    || aspect <= 0.0
                {
                    return Err(invalid_view());
                }
                let tangent = (f64::from(vertical_fov_degrees).to_radians() * 0.5).tan();
                let scale = w_scale / tangent;
                if !same_scale(dot(x.normal, x.normal), (scale / f64::from(aspect)).powi(2))
                    || !same_scale(dot(y.normal, y.normal), scale * scale)
                    || !perpendicular(x.normal, y.normal)
                    || !perpendicular(x.normal, forward)
                    || !perpendicular(y.normal, forward)
                {
                    return Err(invalid_view());
                }
                Shape::Symmetric(tangent * tangent * (1.0 + f64::from(aspect).powi(2)))
            }
            Projection::Perspective | Projection::Orthographic => {
                let (u, v, width) = if orthographic {
                    (x.at(eye64), y.at(eye64), w.constant)
                } else {
                    (dot(x.normal, forward), dot(y.normal, forward), w_scale)
                };
                let corners = std::array::from_fn(|corner| {
                    let horizontal = if corner & 1 == 0 { -width } else { width };
                    let vertical = if corner & 2 == 0 { -width } else { width };
                    std::array::from_fn(|axis| {
                        ((horizontal - u) * right[axis] + (vertical - v) * up[axis]) / divisor
                    })
                });
                if corners.as_flattened().iter().any(|x| !x.is_finite()) {
                    return Err(invalid_view());
                }
                if orthographic {
                    Shape::Orthographic(corners)
                } else {
                    Shape::Perspective(corners)
                }
            }
        };
        Ok(Self {
            matrix: ClipMatrix::new(clip_from_world),
            eye,
            forward,
            near_far: [near, far],
            shape,
            projection,
        })
    }
}

const PROJECTION_ROUNDING: f64 = 32.0 * f32::EPSILON as f64;

#[derive(Clone, Copy)]
struct Plane {
    normal: [f64; 3],
    constant: f64,
}

impl Plane {
    fn at(self, point: [f64; 3]) -> f64 {
        dot(self.normal, point) + self.constant
    }

    fn contains(self, point: [f64; 3]) -> bool {
        self.at(point).abs() <= PROJECTION_ROUNDING * self.scale(point)
    }

    fn scale(self, point: [f64; 3]) -> f64 {
        self.constant.abs()
            + self
                .normal
                .into_iter()
                .zip(point)
                .map(|(normal, coordinate)| (normal * coordinate).abs())
                .sum::<f64>()
    }

    fn slope(self, direction: [f64; 3]) -> Result<f64, GraphError> {
        let slope = dot(self.normal, direction);
        let residual = add_scaled(self.normal, direction, -slope);
        let magnitude = dot(self.normal, self.normal).sqrt();
        if dot(residual, residual).sqrt() > PROJECTION_ROUNDING * magnitude {
            return Err(invalid_view());
        }
        Ok(slope)
    }
}

fn same_scale(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= PROJECTION_ROUNDING * expected
}

fn perpendicular(first: [f64; 3], second: [f64; 3]) -> bool {
    dot(first, second).abs()
        <= PROJECTION_ROUNDING * (dot(first, first) * dot(second, second)).sqrt()
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn add_scaled(point: [f64; 3], direction: [f64; 3], scale: f64) -> [f64; 3] {
    std::array::from_fn(|axis| point[axis] + direction[axis] * scale)
}

fn invalid_view() -> GraphError {
    GraphError::invalid_input("invalid PBR view matrix, projection kind, or camera geometry")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_axis_perspective_maps_unprojected_rays_to_the_clip_edges() {
        let matrix = [
            [1.5, 0.0, 0.0, 0.0],
            [0.0, -2.0, 0.0, 0.0],
            [0.25, -0.125, -1.125, -1.0],
            [0.0, 0.0, -1.125, 0.0],
        ];
        for z_axis in [1.0, -1.0] {
            let mut matrix = matrix;
            matrix[2] = matrix[2].map(|word| word * z_axis);
            let input = Camera::new(
                matrix,
                [0.0; 3],
                [0.0, 0.0, -f64::from(z_axis)],
                [1.0, 9.0],
                Projection::Perspective,
            )
            .unwrap();
            let Shape::Perspective(rays) = input.shape else {
                panic!("expected perspective rays")
            };
            for distance in [1.0, 4.0, 9.0] {
                for (ray, [x, y]) in
                    rays.into_iter()
                        .zip([[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]])
                {
                    let relative =
                        add_scaled(input.forward, ray, 1.0).map(|coordinate| coordinate * distance);
                    let project = |row| {
                        f64::from(matrix[3][row])
                            + (0..3)
                                .map(|column| f64::from(matrix[column][row]) * relative[column])
                                .sum::<f64>()
                    };
                    assert!((project(0) / project(3) - x).abs() < 1e-12);
                    assert!((project(1) / project(3) - y).abs() < 1e-12);
                }
            }
        }
        for (kind, planes) in [
            (Projection::Orthographic, [1.0, 9.0]),
            (Projection::Perspective, [1.0, 10.0]),
            (
                Projection::SymmetricPerspective {
                    vertical_fov_degrees: 60.0,
                    aspect: 1.0,
                },
                [1.0, 9.0],
            ),
        ] {
            assert!(Camera::new(matrix, [0.0; 3], [0.0, 0.0, -1.0], planes, kind).is_err());
        }
    }

    #[test]
    fn temporal_depth_is_independent_of_positive_homogeneous_scale() {
        let matrix = [
            [1.5, 0., 0., 0.],
            [0., -2., 0., 0.],
            [0.25, -0.125, -1.125, -1.],
            [0., 0., -1.125, 0.],
        ];
        for factor in [0.25, 8.] {
            let input = Camera::new(
                matrix.map(|column| column.map(|v| v * factor)),
                [0.; 3],
                [0., 0., -1.],
                [1., 9.],
                Projection::Perspective,
            )
            .unwrap();
            let normalized = input.with_inverse().unwrap().unit_clip_depth().unwrap();
            assert_eq!(normalized.clip_from_world(), matrix);
            let raster = normalized
                .with_inverse()
                .unwrap()
                .jittered([0.25, -0.5], [4, 8])
                .unwrap();
            let clip = raster.clip_from_world()[2];
            let inverse = raster.inverse().unwrap().columns();
            for row in 0..4 {
                let restored = inverse
                    .iter()
                    .zip(clip)
                    .map(|(c, w)| c[row] * w)
                    .sum::<f32>();
                assert!((restored - f32::from(row == 2)).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn symmetric_perspective_accepts_either_forward_axis() {
        for forward_z in [-1.0, 1.0] {
            assert!(
                Camera::new(
                    [
                        [1.0, 0.0, 0.0, 0.0],
                        [0.0, -1.0, 0.0, 0.0],
                        [0.0, 0.0, 1.125 * forward_z, forward_z],
                        [0.0, 0.0, -1.125, 0.0],
                    ],
                    [0.0; 3],
                    [0.0, 0.0, f64::from(forward_z)],
                    [1.0, 9.0],
                    Projection::SymmetricPerspective {
                        vertical_fov_degrees: 90.0,
                        aspect: 1.0,
                    },
                )
                .is_ok()
            );
        }
    }

    #[test]
    fn orthographic_view_accepts_both_orientations_and_rejects_a_collapsed_basis() {
        for forward_z in [-1.0, 1.0] {
            let mut matrix = [
                [2.0, 0.0, 0.0, 0.0],
                [0.0, -4.0, 0.0, 0.0],
                [0.0, 0.0, 0.125 * forward_z, 0.0],
                [0.25, -0.5, -0.125, 1.0],
            ];
            let prepare = |matrix| {
                Camera::new(
                    matrix,
                    [0.0; 3],
                    [0.0, 0.0, f64::from(forward_z)],
                    [1.0, 9.0],
                    Projection::Orthographic,
                )
            };
            let Shape::Orthographic(corners) = prepare(matrix).unwrap().shape else {
                panic!("expected orthographic offsets")
            };
            assert_eq!(
                corners,
                [
                    [-0.625, 0.125, 0.0],
                    [0.375, 0.125, 0.0],
                    [-0.625, -0.375, 0.0],
                    [0.375, -0.375, 0.0],
                ]
            );
            matrix[1][1] = 0.0;
            assert!(prepare(matrix).is_err());
        }
    }
}
