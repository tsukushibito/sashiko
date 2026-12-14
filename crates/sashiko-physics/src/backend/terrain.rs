use super::{BodyId, ColliderId, PhysicsWorld, r, vector};
use sashiko_math::{Pose3, Vec3};

/// A validated, world-independent triangle mesh ready for publication.
/// Building the spatial index needs no access to the simulation.
pub struct PreparedStaticMesh {
    pose: Pose3,
    shape: r::ColliderBuilder,
}

impl PreparedStaticMesh {
    pub fn new(
        pose: Pose3,
        vertices: &[Vec3],
        triangles: &[[u32; 3]],
    ) -> Result<Self, &'static str> {
        if !pose.translation.to_array().into_iter().all(f32::is_finite)
            || triangles.is_empty()
            || vertices
                .iter()
                .any(|v| !v.to_array().into_iter().all(f32::is_finite))
        {
            return Err("expected finite mesh data and at least one triangle");
        }
        for &[a, b, c] in triangles {
            let get = |i: u32| {
                vertices
                    .get(i as usize)
                    .copied()
                    .ok_or("invalid triangle index")
            };
            let (a, b, c) = (get(a)?, get(b)?, get(c)?);
            let n = (b - a).cross(c - a);
            if n.normalize_or_zero() == Vec3::ZERO {
                return Err("degenerate triangle");
            }
        }
        let shape = r::ColliderBuilder::trimesh(
            vertices.iter().copied().map(vector).collect(),
            triangles.to_vec(),
        )
        .map_err(|_| "cannot prepare collision mesh")?;
        Ok(Self { pose, shape })
    }

    /// Insert at a simulation boundary. Synchronize the world after the batch.
    pub fn install(self, world: &mut PhysicsWorld) -> (BodyId, ColliderId) {
        world.insert(self.pose, r::RigidBodyBuilder::fixed(), self.shape)
    }
}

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
    pub fn prepare_collision(&self) -> Result<PreparedStaticMesh, &'static str> {
        PreparedStaticMesh::new(Pose3::IDENTITY, &self.points, &self.faces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bodies;
    #[test]
    fn collision_and_draw_surface_share_a_diagonal() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let shape = std::thread::spawn(|| {
            HeightGrid::sample(Vec3::ZERO, 2, 1., |x, z| x * z)
                .unwrap()
                .prepare_collision()
                .unwrap()
        })
        .join()
        .unwrap();
        let (body, _) = shape.install(&mut world);
        world.synchronize();
        let hit = world
            .ray(Vec3::new(0.75, 2., 0.75), -Vec3::Y * 3., Bodies::Fixed)
            .unwrap();
        assert!((hit.point.y() - 0.5).abs() < 0.001);
        world.remove_body(body).unwrap();
        world.synchronize();
        assert!(
            world
                .ray(Vec3::new(0.75, 2., 0.75), -Vec3::Y * 3., Bodies::Fixed)
                .is_none()
        );
        assert!(HeightGrid::sample(Vec3::ZERO, 1, 1., |_, _| f32::NAN).is_err());
    }
}
