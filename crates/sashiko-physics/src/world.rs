//! Fixed-tick physics. Handles identify both the issuing world and the particular
//! incarnation of a slot. No simulation resource grows during a tick.
use crate::{
    Determinism, PhysicsCapacity, PhysicsConfig, PhysicsError,
    collision::{Bounds, Cuboid, Frame, finite},
    config::reserved,
};
use sashiko_jobs::SharedJobs;
use sashiko_math::{Pose3, Vec3};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

mod body;
mod bvh;
mod digest;
mod joint;
mod query;
mod snapshot;
mod solver;
mod terrain;

use bvh::{Mesh, Tree};
pub use joint::{JointId, JointKey};
pub use query::{Bodies, CapsuleMotor, CharacterMove, Hit, RayQuery};
pub use snapshot::WorldSnapshot;
use solver::{Manifold, Workspace};
pub use terrain::{HeightGrid, PreparedStaticMesh};

/// A monotonic serial disambiguates slot reuse, including after streaming.
/// Stable across a snapshot or a replay of the same input sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyKey {
    serial: u64,
    slot: usize,
}

impl BodyKey {
    /// Unique within this world's input history, including recycled slots.
    pub fn serial(self) -> u64 {
        self.serial
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyId {
    world: u64,
    key: BodyKey,
}
impl BodyId {
    pub fn key(self) -> BodyKey {
        self.key
    }
    pub fn collider(self) -> ColliderId {
        ColliderId(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColliderId(BodyId);
impl ColliderId {
    pub fn body(self) -> BodyId {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Fixed,
    Dynamic { lock_rotation: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub friction: f32,
    pub restitution: f32,
}
impl Material {
    fn valid(self) -> bool {
        (self.friction * self.friction).is_finite()
            && self.friction >= 0.
            && (0. ..=1.).contains(&self.restitution)
    }
}
impl Default for Material {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.,
        }
    }
}

fn next_world() -> Result<u64, PhysicsError> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| PhysicsError::Exhausted)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactChange {
    Began,
    Ended,
}

/// Transitions for a body pair. Keys remain useful after a slot is retired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactEvent {
    pub pair: [BodyKey; 2],
    pub change: ContactChange,
}

#[derive(Clone, Copy, Debug)]
struct Joint {
    serial: u64,
    pair: [BodyKey; 2],
    distance: f32,
    impulse: f32,
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Box(Vec3),
    Mesh(Bounds),
}

#[derive(Clone, Copy, Debug)]
struct Body {
    key: BodyKey,
    shape: Shape,
    pose: Pose3,
    target: Option<Vec3>,
    velocity: Vec3,
    spin: Vec3,
    inv_mass: f32,
    inv_inertia: Vec3,
    material: Material,
    quiet: u16,
}

impl Body {
    fn dynamic(self) -> bool {
        self.inv_mass > 0.
    }
    fn matches(self, filter: Bodies) -> bool {
        filter == Bodies::All || (filter == Bodies::Dynamic) == self.dynamic()
    }
    fn bounds(self) -> Bounds {
        match self.shape {
            Shape::Box(half) if self.pose.rotation == sashiko_math::Rotation3::IDENTITY => {
                Bounds::around(self.pose.translation, half)
            }
            Shape::Box(half) => Cuboid::new(self.pose, half).bounds(),
            Shape::Mesh(bounds) => Frame::new(self.pose).world_bounds(bounds),
        }
    }
    fn cuboid(self) -> Cuboid {
        let Shape::Box(half) = self.shape else {
            unreachable!("dynamic shape")
        };
        Cuboid::new(self.pose, half)
    }
    fn awake(&mut self) {
        self.quiet = 0;
    }
    #[inline(always)]
    fn inertia(&self, world: Vec3) -> Vec3 {
        if self.inv_inertia == Vec3::ZERO {
            return Vec3::ZERO;
        }
        if self.inv_inertia == Vec3::ONE * self.inv_inertia.x() {
            return world * self.inv_inertia.x();
        }
        self.anisotropic_inertia(Frame::new(self.pose), world)
    }
    #[inline]
    fn anisotropic_inertia(&self, frame: Frame, world: Vec3) -> Vec3 {
        let v = frame.local_vector(world);
        frame.rotate([0, 1, 2].map(|i| v[i] * self.inv_inertia[i]).into())
    }
}

struct State {
    touching: Vec<[BodyKey; 2]>,
    slots: Vec<Option<Body>>,
    free: Vec<usize>,
    manifolds: Vec<Manifold>,
    joints: Vec<Joint>,
    events: Vec<ContactEvent>,
    serial: u64,
    tick: u64,
    origin: [f64; 3],
}

impl State {
    fn prepare(cap: PhysicsCapacity) -> Result<Self, PhysicsError> {
        Ok(Self {
            slots: reserved(cap.bodies)?,
            touching: reserved(cap.contacts)?,
            free: reserved(cap.bodies)?,
            manifolds: reserved(cap.contacts)?,
            joints: reserved(cap.joints)?,
            events: reserved(
                cap.contacts
                    .checked_mul(solver::EVENTS_PER_CONTACT)
                    .ok_or(PhysicsError::Allocation)?,
            )?,
            serial: 0,
            tick: 0,
            origin: [0.; 3],
        })
    }
    fn next(&mut self) -> Result<u64, PhysicsError> {
        self.serial = self.serial.checked_add(1).ok_or(PhysicsError::Exhausted)?;
        Ok(self.serial)
    }
    fn find(&self, key: BodyKey) -> Option<&Body> {
        self.slots.get(key.slot)?.as_ref().filter(|b| b.key == key)
    }

    fn copy_from(&mut self, other: &Self) {
        self.manifolds.clone_from(&other.manifolds);
        self.events.clone_from(&other.events);
        self.copy_structure(other);
    }
    // Step input excludes the previous event output and the contact
    // array, which can be read directly from the previous state.
    fn copy_structure(&mut self, other: &Self) {
        self.slots.clone_from(&other.slots);
        self.free.clone_from(&other.free);
        self.joints.clone_from(&other.joints);
        self.touching.clone_from(&other.touching);
        self.serial = other.serial;
        self.tick = other.tick;
        self.origin = other.origin;
    }
}

/// One fully CPU-resident world. All queries can be executed without a graphics device.
pub struct PhysicsWorld {
    id: u64,
    config: PhysicsConfig,
    state: State,
    meshes: Vec<Option<Arc<Mesh>>>,
    tree: Tree,
    dirty: bool,
    // Set only after reaching a fixed point of the contact history. Any
    // mutation of the inputs to step (including restore) must invalidate it.
    settled: bool,
    work: Workspace,
    workers: Option<SharedJobs>,
}

impl PhysicsWorld {
    pub fn new(gravity: Vec3, timestep: f32) -> Self {
        Self::prepare(PhysicsConfig {
            gravity,
            timestep,
            ..Default::default()
        })
        .expect("invalid physics world or out of memory")
    }

    pub fn prepare(config: PhysicsConfig) -> Result<Self, PhysicsError> {
        if !finite(config.gravity)
            || config.timestep <= 0.
            || !solver::valid_timestep(config.timestep)
        {
            return Err(PhysicsError::InvalidParameter);
        }
        if config.determinism == Determinism::CrossBackend || !config.determinism.supports_host() {
            return Err(PhysicsError::UnsupportedExecution);
        }
        let cap = config.capacity;
        Ok(Self {
            id: next_world()?,
            config,
            state: State::prepare(cap)?,
            meshes: reserved(cap.bodies)?,
            tree: Tree::prepare(cap.bodies)?,
            dirty: false,
            settled: false,
            work: Workspace::prepare(cap)?,
            workers: None,
        })
    }

    pub fn config(&self) -> PhysicsConfig {
        self.config
    }
    pub fn tick(&self) -> u64 {
        self.state.tick
    }
    pub fn origin(&self) -> [f64; 3] {
        self.state.origin
    }
    /// The last committed tick, in contact update order. Each update emits
    /// endings before beginnings, each ordered by pair. See [Self::step]
    /// for the update cadence. Borrow until the next edit.
    pub fn events(&self) -> &[ContactEvent] {
        &self.state.events
    }

    /// Use the host's shared team for candidate search, contact generation,
    /// constraint solving and ray batches. By default the caller runs alone.
    /// The same team can be shared with animation and rendering. If it is
    /// busy this world can continue on its caller without waiting for it.
    pub fn set_workers(&mut self, workers: Option<SharedJobs>) {
        self.workers = workers;
    }

    /// An explicit change boundary. Failure leaves the entire old world usable.
    pub fn reserve(&mut self, cap: PhysicsCapacity) -> Result<(), PhysicsError> {
        let old = self.config.capacity;
        if cap.bodies < old.bodies
            || cap.contacts < old.contacts
            || cap.pairs < old.pairs
            || cap.joints < old.joints
        {
            return Err(PhysicsError::InvalidParameter);
        }
        let mut replacement = Self::prepare(PhysicsConfig {
            capacity: cap,
            ..self.config
        })?;
        replacement.id = self.id;
        replacement.workers = self.workers.clone();
        replacement.state.copy_from(&self.state);
        replacement.meshes.extend(self.meshes.iter().cloned());
        replacement.synchronize();
        *self = replacement;
        Ok(())
    }

    /// Move the local origin by delta without advancing time or waking a resting island.
    pub fn shift_origin(&mut self, delta: Vec3) -> Result<(), PhysicsError> {
        if !finite(delta)
            || self.state.slots.iter().flatten().any(|b| {
                !finite(b.pose.translation - delta) || b.target.is_some_and(|p| !finite(p - delta))
            })
        {
            return Err(PhysicsError::InvalidParameter);
        }
        for b in self.state.slots.iter_mut().flatten() {
            b.pose.translation = b.pose.translation - delta;
            b.target = b.target.map(|p| p - delta);
        }
        for i in 0..3 {
            self.state.origin[i] += f64::from(delta[i]);
        }
        // Rebasing may round relative positions even while asleep.
        for m in &mut self.state.manifolds {
            m.reusable = false;
        }
        self.dirty = true;
        self.settled = false;
        self.synchronize();
        Ok(())
    }

    /// Publish top-level bounds after a batch of scene edits. Queries during
    /// an edit use the same exact shapes without relying on old bounds.
    pub fn synchronize(&mut self) {
        self.reindex();
        self.work.reset();
        self.dirty = false;
    }

    // Periodic repartitioning only changes BVH traversal order. It does
    // not invalidate the conservative regions around the same leaves.
    fn reindex(&mut self) {
        self.tree.rebuild(
            self.state
                .slots
                .iter()
                .enumerate()
                .filter_map(|(i, s)| s.map(|b| (i, b.bounds()))),
        );
        self.work.reorder(&self.tree);
    }
}
