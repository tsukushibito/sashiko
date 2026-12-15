//! Fixed-tick physics. Handles identify both the issuing world and the particular
//! incarnation of a slot. No simulation resource grows during a tick.
use sashiko_jobs::SharedJobs;
use sashiko_math::{Aabb3, Pose3, Vec3};
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

mod archive;
mod batch;
mod bvh;
mod character;
mod contacts;
mod digest;
mod distance;
mod geometry;
mod independent;
mod query;
mod sat;
mod snapshot;
mod solver;
mod terrain;

pub use batch::{Backend, BatchConfig, BatchError, GpuApi, PendingBatch, PhysicsBatch};
use bvh::{Mesh, Tree};
pub use character::{CapsuleMotor, CharacterMove};
use geometry::{Bounds, Cuboid, Frame, finite};
pub use independent::IndependentBox;
pub use query::RayQuery;
pub use snapshot::WorldSnapshot;
use solver::{Manifold, Workspace};
pub use terrain::{HeightGrid, PreparedStaticMesh};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bodies {
    All,
    Fixed,
    Dynamic,
}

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub collider: ColliderId,
    /// Fraction of the input displacement, in [0, 1].
    pub fraction: f32,
    pub normal: Vec3,
    pub point: Vec3,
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

/// Independent preparation limits. A pair counts a box against a box or a
/// box against one candidate triangle. One contact stores up to four points.
/// Size the pair budget for a swept interval (up to a full tick). Extra
/// padding used only to cache neighbouring pairs does not consume this limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicsCapacity {
    pub bodies: usize,
    pub pairs: usize,
    pub contacts: usize,
    pub joints: usize,
}
impl Default for PhysicsCapacity {
    fn default() -> Self {
        Self {
            bodies: 1024,
            pairs: 2048,
            contacts: 1024,
            joints: 64,
        }
    }
}
impl PhysicsCapacity {
    /// A scene used exclusively for queries needs no solver storage.
    pub const fn queries(bodies: usize) -> Self {
        Self {
            bodies,
            pairs: 0,
            contacts: 0,
            joints: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Bodies,
    Pairs,
    Contacts,
    Joints,
    Results,
    Batch,
    Primitives,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsError {
    Capacity(Limit),
    Allocation,
    InvalidGeometry,
    InvalidParameter,
    WrongWorld,
    IncompatibleSnapshot,
    UnsupportedExecution,
    NumericalFailure,
    Exhausted,
}
pub use PhysicsError::WrongWorld;
impl fmt::Display for PhysicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "physics {self:?}")
    }
}
impl std::error::Error for PhysicsError {}

fn reserved<T>(capacity: usize) -> Result<Vec<T>, PhysicsError> {
    let mut out = Vec::new();
    out.try_reserve_exact(capacity)
        .map_err(|_| PhysicsError::Allocation)?;
    Ok(out)
}

fn next_world() -> Result<u64, PhysicsError> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| PhysicsError::Exhausted)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Determinism {
    /// No bitwise equality requirement.
    None,
    /// Same host, build and execution backend. CPU job count may vary.
    Local,
    /// Matching CPU replay on the tested build/target combinations.
    CrossPlatform,
    /// Integer independent motion only, including during backend changes.
    CrossBackend,
}

impl Determinism {
    fn supports_host(self) -> bool {
        self != Self::CrossPlatform
            || cfg!(any(
                target_arch = "x86_64",
                target_arch = "wasm32",
                target_arch = "aarch64"
            ))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PhysicsConfig {
    pub gravity: Vec3,
    pub timestep: f32,
    pub capacity: PhysicsCapacity,
    pub determinism: Determinism,
}
impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            gravity: -Vec3::Y * 9.81,
            timestep: 1. / 60.,
            capacity: PhysicsCapacity::default(),
            determinism: Determinism::Local,
        }
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JointKey(u64);
impl JointKey {
    pub fn serial(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JointId {
    world: u64,
    serial: u64,
}
impl JointId {
    pub fn key(self) -> JointKey {
        JointKey(self.serial)
    }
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

fn box_properties(half: Vec3, kind: BodyKind) -> Result<(f32, Vec3), PhysicsError> {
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

    fn insert(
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

    fn index(&self, id: BodyId) -> Result<usize, PhysicsError> {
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
    pub fn joint_by_serial(&self, serial: u64) -> Option<JointId> {
        self.joint_id(JointKey(serial))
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

    /// A bilateral centre-to-centre distance constraint.
    pub fn add_distance_joint(
        &mut self,
        a: BodyId,
        b: BodyId,
        distance: f32,
    ) -> Result<JointId, PhysicsError> {
        let i = self.index(a)?;
        let j = self.index(b)?;
        if a == b
            || !distance.is_finite()
            || distance <= 0.
            || !(self.state.slots[i].unwrap().dynamic() || self.state.slots[j].unwrap().dynamic())
        {
            return Err(PhysicsError::InvalidParameter);
        }
        if self.state.joints.len() == self.config.capacity.joints {
            return Err(PhysicsError::Capacity(Limit::Joints));
        }
        let serial = self.state.next()?;
        self.settled = false;
        self.work.invalidate();
        self.state.joints.push(Joint {
            serial,
            pair: [a.key, b.key],
            distance,
            impulse: 0.,
        });
        self.state.slots[i].as_mut().unwrap().awake();
        self.state.slots[j].as_mut().unwrap().awake();
        Ok(JointId {
            world: self.id,
            serial,
        })
    }

    pub fn joint_id(&self, key: JointKey) -> Option<JointId> {
        self.state
            .joints
            .iter()
            .any(|j| j.serial == key.0)
            .then_some(JointId {
                world: self.id,
                serial: key.0,
            })
    }

    pub fn remove_joint(&mut self, id: JointId) -> Result<(), PhysicsError> {
        if id.world != self.id {
            return Err(WrongWorld);
        }
        let i = self
            .state
            .joints
            .iter()
            .position(|j| j.serial == id.serial)
            .ok_or(WrongWorld)?;
        self.settled = false;
        self.work.invalidate();
        for key in self.state.joints.remove(i).pair {
            self.state.slots[key.slot].as_mut().unwrap().awake();
        }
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
