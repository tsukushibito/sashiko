//! Bounded hand-off between asynchronous region loaders and the fixed-tick world.
//! A request can travel to workers. Only the simulation thread owns the table.
//! Keep the previous floor active until the destination has been published.
use sashiko_math::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

pub mod capacity;
mod loader;
mod memory;
mod scheduling;
pub use loader::{LoaderStopped, RegionLoader};
pub use memory::{StreamMemory, StreamPool, StreamReservation, StreamReserveError, StreamUsage};
pub use scheduling::{Prefetch, StreamBudget, StreamCost};

/// Stable horizontal grid coordinates, also suitable for saves with a local placement ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RegionId {
    pub x: i32,
    pub z: i32,
}

impl RegionId {
    /// Center first, then edge neighbors and corners. Clip at the coordinate limits.
    pub fn neighborhood(self) -> impl Iterator<Item = Self> {
        [
            (0, 0),
            (0, -1),
            (1, 0),
            (0, 1),
            (-1, 0),
            (-1, -1),
            (1, -1),
            (1, 1),
            (-1, 1),
        ]
        .into_iter()
        .filter_map(move |(x, z)| {
            Some(Self {
                x: self.x.checked_add(x)?,
                z: self.z.checked_add(z)?,
            })
        })
    }

    pub fn neighbors_or_same(self, other: Self) -> bool {
        self.x.abs_diff(other.x) <= 1 && self.z.abs_diff(other.z) <= 1
    }

    /// Express a region-local point in a nearby simulation origin. Subtract grid
    /// indices before conversion so distant coordinates retain sub-metre detail.
    pub fn relative_to(self, origin: Self, local: Vec3, side: f32) -> Vec3 {
        assert!(side > 0. && side.is_finite());
        let offset = |a: i32, b: i32| (i64::from(a) - i64::from(b)) as f32 * side;
        local + Vec3::new(offset(self.x, origin.x), 0., offset(self.z, origin.z))
    }
}

/// Ephemeral request identity. Never persist it as a placement or region ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    region: RegionId,
    slot: usize,
    generation: u64,
}

impl Request {
    pub fn region(self) -> RegionId {
        self.region
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestError {
    AlreadyRequested(Request),
    Full,
    GenerationsExhausted,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PublishError<E> {
    Stale,
    Prepare(E),
}

enum Slot<T> {
    Free,
    Loading(Request),
    Active {
        request: Request,
        since: u64,
        value: T,
    },
}

impl<T> Slot<T> {
    fn request(&self) -> Option<Request> {
        match self {
            Self::Free => None,
            Self::Loading(ticket)
            | Self::Active {
                request: ticket, ..
            } => Some(*ticket),
        }
    }
}

/// Capacity includes pending requests. T owns a complete playable region, including
/// collision and navigation handles. Visual-only distant scenery can stream independently.
pub struct Regions<T> {
    slots: Box<[Slot<T>]>,
}

impl<T> Regions<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: std::iter::repeat_with(|| Slot::Free)
                .take(capacity)
                .collect(),
        }
    }

    pub fn request(&mut self, region: RegionId) -> Result<Request, RequestError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut free = None;
        for (i, s) in self.slots.iter().enumerate() {
            match s.request() {
                Some(r) if r.region == region => return Err(RequestError::AlreadyRequested(r)),
                None => free = Some(i),
                _ => {}
            }
        }
        let slot = free.ok_or(RequestError::Full)?;
        let generation = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| RequestError::GenerationsExhausted)?;
        let request = Request {
            region,
            slot,
            generation,
        };
        self.slots[slot] = Slot::Loading(request);
        Ok(request)
    }

    /// Cancel pending I/O, including failures. Old completions cannot cancel newer work.
    pub fn cancel(&mut self, request: Request) -> bool {
        if let Some(slot) = self.slots.get_mut(request.slot)
            && matches!(slot, Slot::Loading(current) if *current == request)
        {
            *slot = Slot::Free;
            return true;
        }
        false
    }

    /// Includes in-flight requests, so scheduling and eviction need no world-sized index.
    pub fn requests(&self) -> impl Iterator<Item = Request> + '_ {
        self.slots.iter().filter_map(Slot::request)
    }

    pub fn resident(&self) -> impl Iterator<Item = (Request, &T)> {
        self.slots.iter().filter_map(|s| match s {
            Slot::Active { request, value, .. } => Some((*request, value)),
            _ => None,
        })
    }

    pub fn loading(&self, request: Request) -> bool {
        matches!(self.slots.get(request.slot), Some(Slot::Loading(current)) if *current == request)
    }

    /// Update per-region state at an explicit world change boundary.
    pub fn resident_mut(&mut self) -> impl Iterator<Item = (Request, &mut T)> {
        self.slots.iter_mut().filter_map(|s| match s {
            Slot::Active { request, value, .. } => Some((*request, value)),
            _ => None,
        })
    }

    /// Call at a fixed tick boundary with all required inputs ready. A stale response
    /// never runs the installer. On failure the request remains pending for retry or
    /// cancellation. Installers must roll back external side effects on failure.
    pub fn publish<E>(
        &mut self,
        request: Request,
        tick: u64,
        install: impl FnOnce() -> Result<T, E>,
    ) -> Result<(), PublishError<E>> {
        let Some(slot) = self.slots.get_mut(request.slot) else {
            return Err(PublishError::Stale);
        };
        if !matches!(slot, Slot::Loading(current) if *current == request) {
            return Err(PublishError::Stale);
        }
        let value = install().map_err(PublishError::Prepare)?;
        *slot = Slot::Active {
            request,
            since: tick,
            value,
        };
        Ok(())
    }

    /// Replay records region ID and activation tick, independent of I/O timing.
    pub fn active(&self, id: RegionId) -> Option<(&T, u64)> {
        self.slots.iter().find_map(|slot| match slot {
            Slot::Active {
                request,
                since,
                value,
            } if request.region == id => Some((value, *since)),
            _ => None,
        })
    }

    /// An event queued for an earlier activation must not mutate its replacement.
    pub fn active_mut(&mut self, ticket: Request) -> Option<&mut T> {
        match self.slots.get_mut(ticket.slot)? {
            Slot::Active { request, value, .. } if *request == ticket => Some(value),
            _ => None,
        }
    }

    /// Recover ownership for saving and deferred resource retirement. No waiting or
    /// automatic eviction. Call only after the player has a replacement floor.
    pub fn retire(&mut self, request: Request) -> Option<T> {
        let slot = self.slots.get_mut(request.slot)?;
        if !matches!(slot, Slot::Active { request: current, .. } if *current == request) {
            return None;
        }
        let Slot::Active { value, .. } = std::mem::replace(slot, Slot::Free) else {
            unreachable!()
        };
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: RegionId = RegionId { x: 0, z: 0 };
    const BRIDGE: RegionId = RegionId { x: 1, z: 0 };

    #[test]
    fn cancelled_and_duplicate_completions_never_install_actors() {
        let mut world = Regions::new(2);
        let floor = world.request(HOME).unwrap();
        world.publish(floor, 1, || Ok::<_, ()>(10)).unwrap();
        let old = world.request(BRIDGE).unwrap();
        assert_eq!(
            world.request(BRIDGE),
            Err(RequestError::AlreadyRequested(old))
        );
        assert_eq!(
            world.request(RegionId { x: 2, z: 0 }),
            Err(RequestError::Full)
        );
        assert!(world.cancel(old));
        let new = world.request(BRIDGE).unwrap();
        assert!(!world.cancel(old));
        assert_eq!(
            world.publish::<()>(old, 2, || panic!()),
            Err(PublishError::Stale)
        );
        assert_eq!(
            world.publish(new, 3, || Err("missing collision")),
            Err(PublishError::Prepare("missing collision"))
        );
        assert_eq!(world.active(HOME), Some((&10, 1)));
        assert!(world.active(BRIDGE).is_none());
        world.publish(new, 4, || Ok::<_, ()>(11)).unwrap();
        assert!(!world.cancel(new));
        assert_eq!(
            world.publish::<()>(new, 5, || panic!()),
            Err(PublishError::Stale)
        );
        assert!(world.retire(old).is_none());
        assert_eq!(world.active(BRIDGE), Some((&11, 4)));
        assert!(world.active_mut(old).is_none());
        *world.active_mut(new).unwrap() += 1;
        assert_eq!(world.active(BRIDGE), Some((&12, 4)));
        assert_eq!(world.retire(floor), Some(10));
        assert_eq!(world.retire(floor), None);
    }

    #[test]
    fn restart_invalidates_pending_requests_and_keeps_local_precision() {
        let mut world = Regions::<()>::new(1);
        let request = world.request(HOME).unwrap();
        let mut other = Regions::<()>::new(1);
        let _live = other.request(HOME).unwrap();
        assert_eq!(
            other.publish::<()>(request, 1, || panic!()),
            Err(PublishError::Stale)
        );
        let a = RegionId {
            x: i32::MAX,
            z: i32::MIN,
        };
        let b = RegionId {
            x: i32::MAX - 1,
            z: i32::MIN + 1,
        };
        assert_eq!(
            a.relative_to(b, Vec3::ONE * 0.25, 8.),
            Vec3::new(8.25, 0.25, -7.75)
        );
    }
}
