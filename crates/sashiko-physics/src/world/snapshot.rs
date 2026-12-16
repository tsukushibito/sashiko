//! Prepared checkpoints and portable snapshots share the same world invariants.
mod archive;

use super::{Mesh, PhysicsWorld, State, next_world};
use crate::{PhysicsCapacity, PhysicsConfig, PhysicsError, config::reserved};
use std::sync::Arc;

impl State {
    fn fits(&self, cap: PhysicsCapacity) -> bool {
        self.slots.len() <= cap.bodies
            && self.manifolds.len() <= cap.contacts
            && self.joints.len() <= cap.joints
            && self.events.len() <= cap.contacts * super::solver::EVENTS_PER_CONTACT
            && self.touching.len() <= cap.contacts
    }
}

/// A prepared in-memory checkpoint. Holds immutable collision assets alive.
/// Capture into the same storage on ordinary ticks; prepare a new checkpoint
/// when replacing the set of mesh assets.
pub struct WorldSnapshot {
    config: PhysicsConfig,
    state: State,
    meshes: Vec<Option<Arc<Mesh>>>,
}

impl WorldSnapshot {
    pub fn tick(&self) -> u64 {
        self.state.tick
    }

    fn compatible(&self, world: &PhysicsWorld) -> bool {
        self.config.gravity.to_array().map(f32::to_bits)
            == world.config.gravity.to_array().map(f32::to_bits)
            && self.config.timestep.to_bits() == world.config.timestep.to_bits()
            && self.config.determinism == world.config.determinism
    }

    pub fn capture(&mut self, world: &PhysicsWorld) -> Result<(), PhysicsError> {
        if !self.compatible(world)
            || !world.state.fits(self.config.capacity)
            || (0..self.meshes.len().max(world.meshes.len())).any(|i| {
                match (
                    self.meshes.get(i).and_then(Option::as_ref),
                    world.meshes.get(i).and_then(Option::as_ref),
                ) {
                    (None, None) => false,
                    (Some(m), Some(n)) => !Arc::ptr_eq(m, n),
                    _ => true,
                }
            })
        {
            return Err(PhysicsError::IncompatibleSnapshot);
        }
        self.meshes.resize_with(world.meshes.len(), || None);
        self.state.copy_from(&world.state);
        Ok(())
    }
}

impl PhysicsWorld {
    pub fn snapshot(&self) -> Result<WorldSnapshot, PhysicsError> {
        let mut state = State::prepare(self.config.capacity)?;
        state.copy_from(&self.state);
        let mut meshes = reserved(self.config.capacity.bodies)?;
        meshes.extend(self.meshes.iter().cloned());
        Ok(WorldSnapshot {
            config: self.config,
            state,
            meshes,
        })
    }

    /// Restoring starts a fresh handle epoch. Resolve retained stable keys
    /// with body_id() before exposing handles again, including after rollback.
    pub fn restore(&mut self, snapshot: &WorldSnapshot) -> Result<(), PhysicsError> {
        if !snapshot.compatible(self) || !snapshot.state.fits(self.config.capacity) {
            return Err(PhysicsError::IncompatibleSnapshot);
        }
        self.id = next_world()?;
        self.settled = false;
        self.state.copy_from(&snapshot.state);
        self.meshes.clone_from(&snapshot.meshes);
        self.synchronize();
        Ok(())
    }
}
