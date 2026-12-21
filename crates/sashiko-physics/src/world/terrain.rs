use super::{BodyId, ColliderId, Mesh, PhysicsWorld, Shape};
use crate::{PhysicsError, collision::finite};
use sashiko_math::{Pose3, Vec3};
use sashiko_terrain::HeightGrid;
use std::sync::Arc;

/// A validated, world-independent triangle mesh ready for publication.
/// Building the spatial index needs no access to the simulation.
#[derive(Clone)]
pub struct PreparedStaticMesh {
    pose: Pose3,
    pub(super) mesh: Arc<Mesh>,
}

impl PreparedStaticMesh {
    /// Build a collider with the exact faces and world positions used by drawing.
    pub fn from_grid(grid: &HeightGrid) -> Result<Self, PhysicsError> {
        Self::new(Pose3::IDENTITY, grid.vertices(), grid.triangles())
    }

    pub fn new(
        pose: Pose3,
        vertices: &[Vec3],
        triangles: &[[u32; 3]],
    ) -> Result<Self, PhysicsError> {
        if !finite(pose.translation) {
            return Err(PhysicsError::InvalidParameter);
        }
        let mesh = Arc::new(Mesh::prepare(vertices, triangles)?);
        Ok(Self { pose, mesh })
    }

    /// Prepare a separate collider at the same pose. Height-only edits
    /// refit the prior tree. Other changes rebuild its spatial partition.
    pub fn edited(&self, vertices: &[Vec3], triangles: &[[u32; 3]]) -> Result<Self, PhysicsError> {
        let mesh = Mesh::prepare_after(vertices, triangles, Some(&self.mesh))?;
        Ok(Self {
            pose: self.pose,
            mesh: Arc::new(mesh),
        })
    }

    /// Shares the prepared index. Keep this asset to reinstall it after
    /// retirement or capacity recovery without any heap traffic on the caller.
    pub fn install(&self, world: &mut PhysicsWorld) -> Result<(BodyId, ColliderId), PhysicsError> {
        world.insert(
            self.pose,
            Shape::Mesh(self.mesh.bounds),
            0.,
            Vec3::ZERO,
            Some(self.mesh.clone()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bodies;
    #[test]
    fn edited_height_bounds_are_isolated_and_match_fresh_collision() {
        let original = [Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Z + Vec3::X];
        let faces = [[0, 1, 2], [2, 1, 3]];
        let base = PreparedStaticMesh::new(Pose3::IDENTITY, &original, &faces).unwrap();
        let mut raised = original;
        raised[3] += Vec3::Y * 4.;
        let hit = |mesh: &PreparedStaticMesh| {
            let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
            mesh.install(&mut world).unwrap();
            world.synchronize();
            world
                .ray(Vec3::new(0.9, 5., 0.9), -Vec3::Y * 6., Bodies::Fixed)
                .unwrap()
                .point
        };
        let edit = base.edited(&raised, &faces).unwrap();
        assert!(hit(&edit).y() > 3.);
        assert_eq!(
            hit(&edit),
            hit(&PreparedStaticMesh::new(Pose3::IDENTITY, &raised, &faces).unwrap())
        );
        assert_eq!(hit(&base).y(), 0.);
        assert!(edit.edited(&raised, &[[0, 1, 5]]).is_err());
        assert!(edit.edited(&raised, &[[0, 0, 2]]).is_err());
        assert_eq!(hit(&edit.edited(&original, &faces).unwrap()), hit(&base));
    }

    #[test]
    fn collision_and_draw_surface_share_a_diagonal() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let shape = std::thread::spawn(|| {
            let grid = HeightGrid::sample(Vec3::ZERO, 2, 1., |x, z| x * z).unwrap();
            PreparedStaticMesh::from_grid(&grid).unwrap()
        })
        .join()
        .unwrap();
        let (body, _) = shape.install(&mut world).unwrap();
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
