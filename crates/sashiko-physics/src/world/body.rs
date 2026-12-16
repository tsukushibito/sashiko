//! Body registration, edits and invalidation at tick boundaries.
use super::{
    Body, BodyId, BodyKey, BodyKind, ColliderId, Material, Mesh, PhysicsWorld, PreparedStaticMesh,
    Shape, solver,
};
use crate::{Limit, PhysicsError, WrongWorld, collision::finite};
use sashiko_math::{Pose3, Vec3};
use std::sync::Arc;

pub(super) fn box_properties(half: Vec3, kind: BodyKind) -> Result<(f32, Vec3), PhysicsError> {
    if !finite(half) || half.to_array().into_iter().any(|x| x <= 0.) {
        return Err(PhysicsError::InvalidGeometry);
    }
    let mut mass = 0.;
    let mut inertia = Vec3::ZERO;
    if let BodyKind::Dynamic { lock_rotation } = kind {
        // Uniform density of one mass unit per cubic metre.
        mass = 1. / (8. * half.x() * half.y() * half.z());
        if !lock_rotation {
            inertia = [0, 1, 2]
                .map(|i| {
                    let u = half[(i + 1) % 3];
                    let v = half[(i + 2) % 3];
                    3. * mass / (u * u + v * v)
                })
                .into();
        }
        if mass <= 0. || !mass.is_finite() || !finite(inertia) {
            return Err(PhysicsError::InvalidGeometry);
        }
    }
    Ok((mass, inertia))
}

impl PhysicsWorld {
    pub fn add_box(
        &mut self,
        pose: Pose3,
        half: Vec3,
        kind: BodyKind,
    ) -> Result<(BodyId, ColliderId), PhysicsError> {
        let (mass, inertia) = box_properties(half, kind)?;
        self.insert(pose, Shape::Box(half), mass, inertia, None)
    }

    /// Prepare mesh-local triangles at a load boundary. Use [`PreparedStaticMesh`]
    /// to build the index on a loader thread, then install at a tick boundary.
    pub fn add_static_mesh(
        &mut self,
        pose: Pose3,
        vertices: &[Vec3],
        triangles: &[[u32; 3]],
    ) -> Result<(BodyId, ColliderId), PhysicsError> {
        PreparedStaticMesh::new(pose, vertices, triangles)?.install(self)
    }

    pub(super) fn insert(
        &mut self,
        pose: Pose3,
        shape: Shape,
        inv_mass: f32,
        inv_inertia: Vec3,
        mesh: Option<Arc<Mesh>>,
    ) -> Result<(BodyId, ColliderId), PhysicsError> {
        if !finite(pose.translation) {
            return Err(PhysicsError::InvalidParameter);
        }
        let slot = self
            .state
            .free
            .last()
            .copied()
            .unwrap_or(self.state.slots.len());
        if slot >= self.config.capacity.bodies {
            return Err(PhysicsError::Capacity(Limit::Bodies));
        }
        let key = BodyKey {
            serial: self.state.next()?,
            slot,
        };
        let body = Some(Body {
            key,
            shape,
            pose,
            target: None,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            inv_mass,
            inv_inertia,
            material: Material::default(),
            quiet: 0,
        });
        if self.state.free.pop().is_some() {
            self.state.slots[slot] = body;
            self.meshes[slot] = mesh;
        } else {
            self.state.slots.push(body);
            self.meshes.push(mesh);
        }
        self.dirty = true;
        self.settled = false;
        self.work.invalidate();
        let id = BodyId {
            world: self.id,
            key,
        };
        Ok((id, id.collider()))
    }

    pub(super) fn index(&self, id: BodyId) -> Result<usize, PhysicsError> {
        if id.world == self.id && self.state.find(id.key).is_some() {
            Ok(id.key.slot)
        } else {
            Err(WrongWorld)
        }
    }

    /// Rebind a saved serial when loading a game on a different host.
    pub fn body_by_serial(&self, serial: u64) -> Option<BodyId> {
        let key = self
            .state
            .slots
            .iter()
            .flatten()
            .find(|b| b.key.serial == serial)?
            .key;
        self.body_id(key)
    }

    pub fn body_id(&self, key: BodyKey) -> Option<BodyId> {
        self.state.find(key).map(|_| BodyId {
            world: self.id,
            key,
        })
    }

    pub fn remove_body(&mut self, id: BodyId) -> Result<(), PhysicsError> {
        let i = self.index(id)?;
        self.invalidate(id.key);
        self.state.joints.retain(|j| !j.pair.contains(&id.key));
        self.state.slots[i] = None;
        self.meshes[i] = None;
        self.state.free.push(i);
        self.dirty = true;
        Ok(())
    }

    // A changed support may have been carrying an entire sleeping island.
    fn invalidate(&mut self, key: BodyKey) {
        self.settled = false;
        self.work.invalidate();
        self.state.manifolds.retain(|m| {
            if m.pair.contains(&key) {
                for k in m.pair {
                    if let Some(b) = &mut self.state.slots[k.slot] {
                        b.awake();
                    }
                }
                false
            } else {
                true
            }
        });
        for joint in &mut self.state.joints {
            if joint.pair.contains(&key) {
                joint.impulse = 0.;
                for k in joint.pair {
                    self.state.slots[k.slot].as_mut().unwrap().awake();
                }
            }
        }
    }

    /// Teleport at the current boundary and cancel any pending platform motion.
    pub fn set_pose(&mut self, id: BodyId, pose: Pose3) -> Result<(), PhysicsError> {
        let i = self.index(id)?;
        if !finite(pose.translation) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.invalidate(id.key);
        let b = self.state.slots[i].as_mut().unwrap();
        b.pose = pose;
        b.target = None;
        b.awake();
        self.dirty = true;
        Ok(())
    }

    pub fn set_translation(&mut self, id: BodyId, value: Vec3) -> Result<(), PhysicsError> {
        self.set_pose(id, Pose3::new(value, self.pose(id)?.rotation))
    }

    /// Prescribe the next tick's end position of an infinite-mass box or
    /// mesh. In contrast to teleporting, the surface velocity contributes
    /// to normal and friction impulses. Queries see the last published pose
    /// until step succeeds. The target survives a failed step and a rollback.
    pub fn move_platform(&mut self, id: BodyId, target: Vec3) -> Result<(), PhysicsError> {
        let i = self.index(id)?;
        let body = self.state.slots[i].as_ref().unwrap();
        if body.dynamic() || !finite((target - body.pose.translation) / self.config.timestep) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.invalidate(id.key);
        self.state.slots[i].as_mut().unwrap().target = Some(target);
        Ok(())
    }

    /// Set linear (m/s) and angular (rad/s, world axes) velocity for a dynamic box.
    pub fn set_velocity(
        &mut self,
        id: BodyId,
        linear: Vec3,
        angular: Vec3,
    ) -> Result<(), PhysicsError> {
        self.set_velocities(&[(id, linear, angular)])
    }

    /// Set world-space linear (m/s) and angular (rad/s) velocities together.
    /// Reject the whole slice on any invalid entry. For repeated bodies the
    /// last entry wins. Wake affected bodies immediately, as with
    /// [Self::set_velocity].
    ///
    /// The first override per tick indexes incident constraints. Later
    /// overrides reuse that index until another edit invalidates it.
    /// This also applies to repeated calls to [Self::set_velocity].
    pub fn set_velocities(&mut self, updates: &[(BodyId, Vec3, Vec3)]) -> Result<(), PhysicsError> {
        for &(id, linear, angular) in updates {
            let i = self.index(id)?;
            let body = self.state.slots[i].as_ref().unwrap();
            if !body.dynamic()
                || !finite(linear)
                || !finite(angular)
                || (body.inv_inertia == Vec3::ZERO && angular != Vec3::ZERO)
            {
                return Err(PhysicsError::InvalidParameter);
            }
        }
        if updates.is_empty() {
            return Ok(());
        }
        self.settled = false;
        for &(id, linear, angular) in updates {
            self.work.override_velocity(&mut self.state, id.key);
            let body = self.state.slots[id.key.slot].as_mut().unwrap();
            body.velocity = linear;
            body.spin = angular;
            body.awake();
        }
        Ok(())
    }

    pub fn set_material(&mut self, id: BodyId, material: Material) -> Result<(), PhysicsError> {
        let i = self.index(id)?;
        if !material.valid() {
            return Err(PhysicsError::InvalidParameter);
        }
        self.invalidate(id.key);
        self.state.slots[i].as_mut().unwrap().material = material;
        Ok(())
    }

    pub fn pose(&self, id: BodyId) -> Result<Pose3, PhysicsError> {
        Ok(self.state.slots[self.index(id)?].as_ref().unwrap().pose)
    }

    pub fn velocity(&self, id: BodyId) -> Result<Vec3, PhysicsError> {
        Ok(self.state.slots[self.index(id)?].as_ref().unwrap().velocity)
    }

    pub fn angular_velocity(&self, id: BodyId) -> Result<Vec3, PhysicsError> {
        Ok(self.state.slots[self.index(id)?].as_ref().unwrap().spin)
    }

    pub fn sleeping(&self, id: BodyId) -> Result<bool, PhysicsError> {
        Ok(self.state.slots[self.index(id)?].as_ref().unwrap().quiet >= solver::SLEEP)
    }

    pub fn impulse(&mut self, id: BodyId, impulse: Vec3) -> Result<(), PhysicsError> {
        self.impulse_at(id, impulse, self.pose(id)?.translation)
    }

    pub fn impulse_at(
        &mut self,
        id: BodyId,
        impulse: Vec3,
        point: Vec3,
    ) -> Result<(), PhysicsError> {
        let i = self.index(id)?;
        let body = self.state.slots[i].as_mut().unwrap();
        if !finite(impulse) || !finite(point) {
            return Err(PhysicsError::InvalidParameter);
        }
        let v = body.velocity + impulse * body.inv_mass;
        let w = body.spin + body.inertia((point - body.pose.translation).cross(impulse));
        if !finite(v) || !finite(w) {
            return Err(PhysicsError::NumericalFailure);
        }
        self.settled = false;
        body.velocity = v;
        body.spin = w;
        body.awake();
        Ok(())
    }
}
