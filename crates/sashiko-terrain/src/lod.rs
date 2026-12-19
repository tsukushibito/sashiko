use super::{HeightGrid, Vec3};

/// Symmetric stencil in world space. Neighbouring patches must use the same
/// elevation field and radius, even when they have a different grid spacing.
/// The result is unnormalised so the consumer can build its tangent basis.
pub fn surface_normal(p: Vec3, radius: f32, height: impl Fn(f32, f32) -> f32) -> Vec3 {
    let (x, z) = (p.x(), p.z());
    Vec3::new(
        height(x - radius, z) - height(x + radius, z),
        2. * radius,
        height(x, z - radius) - height(x, z + radius),
    )
}

/// Parent weight at the start of a frame. The caller chooses the fade rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LodTransition(u8);
impl LodTransition {
    pub const PARENT: Self = Self(u8::MAX);
    /// No change in resolution between the previous mesh and this one.
    pub const DETAIL: Self = Self(0);
    pub fn weight(self) -> u8 {
        self.0
    }
    pub fn advance(&mut self, step: u8) {
        self.0 = self.0.saturating_sub(step);
    }
    pub fn settled(self) -> bool {
        self.0 == 0
    }
}

impl HeightGrid {
    /// Fine position and height on the half-resolution parent. Lock the outer
    /// ring to its own samples. An odd patch cannot be halved, so it stays fixed.
    pub fn morph_vertices(&self) -> impl ExactSizeIterator<Item = (Vec3, f32)> + '_ {
        let n = usize::from(self.cells);
        let stride = n + 1;
        self.points
            .iter()
            .copied()
            .enumerate()
            .map(move |(index, point)| {
                let (x, z) = (index % stride, index / stride);
                let d = if n % 2 != 0 || x == 0 || z == 0 || x == n || z == n {
                    0
                } else {
                    match (x % 2, z % 2) {
                        (1, 1) => n, // diagonal between (x+1,z-1) and (x-1,z+1)
                        (1, 0) => 1,
                        (0, 1) => stride,
                        _ => 0,
                    }
                };
                let y = if d == 0 {
                    point.y()
                } else {
                    (self.points[index - d].y() + self.points[index + d].y()) * 0.5
                };
                (point, y)
            })
    }

    /// Build a draw-only fallback with recessed edges to cover resolution
    /// changes. Extra triangles never enter the collision mesh.
    pub fn skirted_mesh<T>(
        &self,
        depth: f32,
        mut vertex: impl FnMut(Vec3) -> T,
    ) -> Result<(Vec<T>, Vec<u32>), &'static str> {
        if !(depth > 0. && depth.is_finite()) {
            return Err("invalid skirt depth");
        }
        let n = u32::from(self.cells);
        let stride = n + 1;
        let size = "skirted mesh capacity";
        let count = self.points.len().checked_add(8 * n as usize).ok_or(size)?;
        u32::try_from(count).map_err(|_| size)?;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        vertices.try_reserve_exact(count).map_err(|_| size)?;
        indices
            .try_reserve_exact(
                self.faces
                    .as_flattened()
                    .len()
                    .checked_add(24 * n as usize)
                    .ok_or(size)?,
            )
            .map_err(|_| size)?;
        vertices.extend(self.points.iter().copied().map(&mut vertex));
        indices.extend_from_slice(self.faces.as_flattened());
        for j in 0..n {
            for (a, b) in [
                (j, j + 1),
                (n * stride + j, n * stride + j + 1),
                (j * stride, (j + 1) * stride),
                (j * stride + n, (j + 1) * stride + n),
            ] {
                let k = vertices.len() as u32;
                for index in [a, b] {
                    let p = self.points[index as usize] - Vec3::Y * depth;
                    if !p.y().is_finite() {
                        return Err("invalid skirt elevation");
                    }
                    vertices.push(vertex(p));
                }
                indices.extend([a, b, k, k, b, k + 1]);
            }
        }
        Ok((vertices, indices))
    }
}
