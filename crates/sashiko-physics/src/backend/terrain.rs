use super::{BodyId, ColliderId, PhysicsWorld};
use sashiko_math::{Pose3, Vec3};

/// A square, Y-up height patch in metres. Build on a loader thread and share
/// the *same* diagonal and boundary samples with graphics and collision.
pub struct HeightGrid {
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
        Ok(Self { points, faces })
    }
    pub fn vertices(&self) -> &[Vec3] {
        &self.points
    }
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.faces
    }
    pub fn install(
        &self,
        world: &mut PhysicsWorld,
    ) -> Result<(BodyId, ColliderId), super::PhysicsError> {
        world.add_static_mesh(Pose3::IDENTITY, &self.points, &self.faces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bodies;
    #[test]
    fn collision_and_draw_surface_share_a_diagonal() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let patch = HeightGrid::sample(Vec3::ZERO, 2, 1., |x, z| x * z).unwrap();
        patch.install(&mut world).unwrap();
        world.synchronize();
        let hit = world
            .ray(Vec3::new(0.75, 2., 0.75), -Vec3::Y * 3., Bodies::Fixed)
            .unwrap();
        assert!((hit.point.y() - 0.5).abs() < 0.001);
        assert!(HeightGrid::sample(Vec3::ZERO, 1, 1., |_, _| f32::NAN).is_err());
    }
}
