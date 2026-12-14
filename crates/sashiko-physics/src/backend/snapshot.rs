use super::{Arc, Mesh, PhysicsCapacity, PhysicsError, PhysicsWorld, State, next_world};

impl State {
    pub(super) fn copy_from(&mut self, other: &Self) {
        self.manifolds.clone_from(&other.manifolds);
        self.events.clone_from(&other.events);
        self.copy_structure(other);
    }
    // Step input excludes the previous event output and the contact
    // array, which can be read directly from the previous state.
    pub(super) fn copy_structure(&mut self, other: &Self) {
        self.slots.clone_from(&other.slots);
        self.free.clone_from(&other.free);
        self.joints.clone_from(&other.joints);
        self.touching.clone_from(&other.touching);
        self.serial = other.serial;
        self.tick = other.tick;
        self.origin = other.origin;
    }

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
    pub(super) config: super::PhysicsConfig,
    pub(super) state: State,
    pub(super) meshes: Vec<Option<Arc<Mesh>>>,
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
        let mut meshes = super::reserved(self.config.capacity.bodies)?;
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
