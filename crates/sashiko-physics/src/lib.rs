//! Prepared 3D physics for Sashiko. Coordinates are Y-up in metres, time in
//! seconds. Use [`PhysicsWorld`] for gameplay, including [`CapsuleMotor`] and
//! coupled rigid bodies. [`PhysicsBatch`] can offload large ray batches and
//! independent effects without changing the solver or requiring a GPU for replay.
//!
//! Prepare capacities at load time, apply commands in a stable order, then
//! advance exactly one fixed tick. A failed step leaves inputs and the last
//! published tick intact. [`PhysicsWorld::reserve`] is an explicit change
//! boundary and can be used before retrying that step.
//!
//! A world runs on its caller by default. For large groups of interacting
//! bodies, pass the host's [shared team](sashiko_jobs::SharedJobs) to
//! [`PhysicsWorld::set_workers`] at startup. The team size includes the
//! caller. Changing it preserves contact order and replay results.
//!
//! ```
//! use sashiko_math::{Pose3, Vec3};
//! use sashiko_physics::{Bodies, BodyKind, PhysicsCapacity, PhysicsConfig, PhysicsWorld};
//!
//! let mut world = PhysicsWorld::prepare(PhysicsConfig {
//!     capacity: PhysicsCapacity { bodies: 2, pairs: 1, contacts: 1, joints: 0 },
//!     ..PhysicsConfig::default()
//! })?;
//! world.add_box(Pose3::from_translation(-Vec3::Y), Vec3::new(8., 1., 8.), BodyKind::Fixed)?;
//! let (id, collider) = world.add_box(
//!     Pose3::from_translation(Vec3::Y * 3.),
//!     Vec3::ONE * 0.5,
//!     BodyKind::Dynamic { lock_rotation: false },
//! )?;
//! for _ in 0..180 {
//!     world.step()?;
//! }
//! assert!((world.pose(id)?.translation.y() - 0.5).abs() < 0.01);
//! let hit = world.ray(Vec3::Y * 4., -Vec3::Y * 6., Bodies::All).unwrap();
//! assert_eq!(hit.collider, collider);
//!
//! // Retain a logical key across a rollback. Each restore starts a new epoch.
//! let key = id.key();
//! let snapshot = world.snapshot()?;
//! world.impulse(id, Vec3::X)?;
//! world.step()?;
//! world.restore(&snapshot)?;
//! let rebound = world.body_id(key).unwrap();
//! assert_eq!(world.velocity(rebound)?, Vec3::ZERO);
//! # Ok::<(), sashiko_physics::PhysicsError>(())
//! ```
//!
//! For repeated saves, preallocate [`WorldSnapshot`] storage with
//! [`PhysicsWorld::snapshot`] and use [`WorldSnapshot::capture`] on each tick.
//! [`PhysicsWorld::write_snapshot`] writes a portable checkpoint to a caller
//! buffer. [`PhysicsWorld::restore_bytes`] validates and allocates at load time.
//!
//! [`IndependentBox`] uses metres **per tick**. Enabling `vulkan` or `d3d12`
//! makes compute available for [`PhysicsBatch`]. [`Backend::Hybrid`] keeps
//! gameplay queries on the CPU. Always finish a [`PendingBatch`] before
//! consuming output, including after a timeout.
//!
//! ```
//! use std::time::Duration;
//! use sashiko_math::{Aabb3, Vec3};
//! use sashiko_physics::{Backend, BatchConfig, BatchError, Determinism, IndependentBox, PhysicsBatch};
//!
//! let mut runner = PhysicsBatch::prepare(BatchConfig {
//!     backend: Backend::Cpu, determinism: Determinism::CrossBackend, capacity: 1,
//! })?;
//! let mut boxes = [IndependentBox::new(
//!     Aabb3::from_center_half_extents(Vec3::ZERO, Vec3::ONE * 0.5),
//!     Aabb3::from_center_half_extents(Vec3::ZERO, Vec3::ONE * 1.5),
//!     Vec3::X, -0.125, 0.5, 0.25,
//! )?];
//! {
//!     let mut pending = runner.advance(&mut boxes)?;
//!     while !pending.finish(Duration::from_millis(5))? {
//!         // Do unrelated work here. Keep polling the same submission.
//!     }
//! }
//! assert_eq!(boxes[0].velocity_per_tick().x(), -0.5);
//! # Ok::<(), BatchError>(())
//! ```

mod batch;
pub mod cloth;
mod collision;
mod config;
mod world;

pub use batch::{
    Backend, BatchConfig, BatchError, GpuApi, IndependentBox, PendingBatch, PhysicsBatch,
};
pub use config::{Determinism, Limit, PhysicsCapacity, PhysicsConfig, PhysicsError, WrongWorld};
pub use world::{
    Bodies, BodyId, BodyKey, BodyKind, CapsuleMotor, CharacterMove, ColliderId, ContactChange,
    ContactEvent, Hit, JointId, JointKey, Material, PhysicsWorld, PreparedStaticMesh, RayQuery,
    WorldSnapshot,
};
