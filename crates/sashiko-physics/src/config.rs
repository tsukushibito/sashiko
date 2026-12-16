//! Shared preparation limits, execution guarantees and failures.
use sashiko_math::Vec3;
use std::fmt;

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

pub(super) fn reserved<T>(capacity: usize) -> Result<Vec<T>, PhysicsError> {
    let mut out = Vec::new();
    out.try_reserve_exact(capacity)
        .map_err(|_| PhysicsError::Allocation)?;
    Ok(out)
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
    pub(super) fn supports_host(self) -> bool {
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
