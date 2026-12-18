//! Terrain samples and mesh topology shared by collision, placement and drawing.
//! All coordinates use metres with +Y up. No renderer or physics handles.
use sashiko_math::Vec3;
mod elevation;
mod lod;
pub use elevation::TerrainEdits;
pub use lod::{LodTransition, surface_normal};

/// A square, Y-up height patch in metres. Build on a loader thread and share
/// the *same* diagonal and boundary samples with graphics and collision.
pub struct HeightGrid {
    cells: u16,
    points: Vec<Vec3>,
    faces: Vec<[u32; 3]>,
}

impl HeightGrid {
    pub fn sample(
        origin: Vec3,
        cells: u16,
        spacing: f32,
        mut elevation: impl FnMut(f32, f32) -> f32,
    ) -> Result<Self, &'static str> {
        if cells == 0 || cells == u16::MAX || !(spacing > 0. && spacing.is_finite()) {
            return Err("invalid height grid dimensions");
        }
        let stride = u32::from(cells) + 1;
        let mut points = Vec::new();
        let mut faces = Vec::new();
        points
            .try_reserve_exact((stride * stride) as usize)
            .map_err(|_| "height grid capacity")?;
        faces
            .try_reserve_exact(
                2usize
                    .checked_mul(usize::from(cells).pow(2))
                    .ok_or("height grid capacity")?,
            )
            .map_err(|_| "height grid capacity")?;
        for z in 0..stride {
            for x in 0..stride {
                let wx = origin.x() + x as f32 * spacing;
                let wz = origin.z() + z as f32 * spacing;
                let p = Vec3::new(wx, origin.y() + elevation(wx, wz), wz);
                if !p.to_array().into_iter().all(f32::is_finite) {
                    return Err("nonfinite elevation");
                }
                points.push(p);
                if x + 1 < stride && z + 1 < stride {
                    let a = z * stride + x;
                    faces.extend([[a, a + stride, a + 1], [a + 1, a + stride, a + stride + 1]]);
                }
            }
        }
        Ok(Self {
            cells,
            points,
            faces,
        })
    }
    pub fn vertices(&self) -> &[Vec3] {
        &self.points
    }
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.faces
    }
}

#[cfg(test)]
mod tests;
