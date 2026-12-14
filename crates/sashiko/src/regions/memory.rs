//! Resident streaming memory. Unlike frame allowances, charges survive a
//! cancellation until the last consumer has actually returned the resource.
use std::sync::{Arc, Mutex};

/// Logical byte estimates supplied by the caller, not native heap sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct StreamMemory {
    pub cpu_bytes: u64,
    pub gpu_bytes: u64,
}

impl StreamMemory {
    pub const ZERO: Self = Self::new(0, 0);

    pub const fn new(cpu_bytes: u64, gpu_bytes: u64) -> Self {
        Self {
            cpu_bytes,
            gpu_bytes,
        }
    }

    fn fits(self, limit: Self) -> bool {
        self.cpu_bytes <= limit.cpu_bytes && self.gpu_bytes <= limit.gpu_bytes
    }

    fn minus(self, other: Self) -> Self {
        Self::new(
            self.cpu_bytes - other.cpu_bytes,
            self.gpu_bytes - other.gpu_bytes,
        )
    }
}

/// Each peak is the high-water mark of that dimension across all owners.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct StreamUsage {
    pub limit: StreamMemory,
    pub reserved: StreamMemory,
    pub peak: StreamMemory,
    pub deferred: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamReserveError {
    /// Even an empty pool cannot admit this request.
    ExceedsLimit,
    /// Retry after releasing other reservations.
    Busy,
}

impl std::fmt::Display for StreamReserveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ExceedsLimit => "stream reservation exceeds pool limit",
            Self::Busy => "stream memory is still in use",
        })
    }
}
impl std::error::Error for StreamReserveError {}

/// Clones share one ledger. Only counter updates take the lock; neither
/// loading nor resource destruction runs inside it. No per-request allocation.
#[derive(Clone, Debug)]
pub struct StreamPool(Arc<Mutex<StreamUsage>>);

impl StreamPool {
    pub fn new(limit: StreamMemory) -> Self {
        Self(Arc::new(Mutex::new(StreamUsage {
            limit,
            reserved: StreamMemory::ZERO,
            peak: StreamMemory::ZERO,
            deferred: 0,
        })))
    }

    pub fn usage(&self) -> StreamUsage {
        *self.0.lock().unwrap()
    }

    /// Reserve both dimensions or neither. Move the returned owner with a job,
    /// its reply, its published content and finally any pending retirement.
    pub fn try_reserve(&self, cost: StreamMemory) -> Result<StreamReservation, StreamReserveError> {
        self.try_reserve_leaving(cost, StreamMemory::ZERO)
    }

    /// Leave space for higher-priority work. The margin is not charged and
    /// can be used immediately by another caller. A margin that cannot fit
    /// alongside the request is a configuration error even in an empty pool.
    pub fn try_reserve_leaving(
        &self,
        cost: StreamMemory,
        margin: StreamMemory,
    ) -> Result<StreamReservation, StreamReserveError> {
        let mut state = self.0.lock().unwrap();
        if !margin.fits(state.limit) || !cost.fits(state.limit.minus(margin)) {
            return Err(StreamReserveError::ExceedsLimit);
        }
        let free = state.limit.minus(state.reserved);
        if !margin.fits(free) || !cost.fits(free.minus(margin)) {
            state.deferred = state.deferred.saturating_add(1);
            return Err(StreamReserveError::Busy);
        }
        state.reserved.cpu_bytes += cost.cpu_bytes;
        state.reserved.gpu_bytes += cost.gpu_bytes;
        state.peak.cpu_bytes = state.peak.cpu_bytes.max(state.reserved.cpu_bytes);
        state.peak.gpu_bytes = state.peak.gpu_bytes.max(state.reserved.gpu_bytes);
        Ok(StreamReservation {
            pool: self.clone(),
            cost,
        })
    }
}

/// A unique charge. Store inside an existing shared resource to account for
/// that resource once regardless of the number of references to it.
#[derive(Debug)]
#[must_use = "dropping a reservation immediately returns its capacity"]
pub struct StreamReservation {
    pool: StreamPool,
    cost: StreamMemory,
}

impl StreamReservation {
    pub fn memory(&self) -> StreamMemory {
        self.cost
    }

    /// Return temporary working memory without giving up the resident bytes.
    /// Increasing either dimension requires a separate admission.
    pub fn shrink_to(&mut self, retained: StreamMemory) {
        assert!(retained.fits(self.cost), "cannot grow a stream reservation");
        let mut state = self.pool.0.lock().unwrap();
        state.reserved = state.reserved.minus(self.cost.minus(retained));
        self.cost = retained;
    }
}

impl Drop for StreamReservation {
    fn drop(&mut self) {
        self.shrink_to(StreamMemory::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_is_atomic_even_at_the_integer_limit() {
        let pool = StreamPool::new(StreamMemory::new(u64::MAX, 30));
        assert_eq!(
            pool.try_reserve_leaving(StreamMemory::new(u64::MAX, 0), StreamMemory::new(1, 0))
                .unwrap_err(),
            StreamReserveError::ExceedsLimit
        );
        let mut held = pool.try_reserve(StreamMemory::new(u64::MAX, 20)).unwrap();
        for (cost, expected) in [
            (StreamMemory::new(0, 31), StreamReserveError::ExceedsLimit),
            (StreamMemory::new(1, 0), StreamReserveError::Busy),
            (StreamMemory::new(0, 11), StreamReserveError::Busy),
        ] {
            assert_eq!(pool.try_reserve(cost).unwrap_err(), expected);
            assert_eq!(pool.usage().reserved, held.memory());
        }
        held.shrink_to(StreamMemory::new(9, 16));
        let next = pool.try_reserve(StreamMemory::new(3, 14)).unwrap();
        assert_eq!(pool.usage().reserved, StreamMemory::new(12, 30));
        assert_eq!(pool.usage().peak, pool.usage().limit);
        assert_eq!(pool.usage().deferred, 2);
        drop((next, held));
        assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
    }

    #[test]
    fn prefetch_cannot_consume_the_space_for_an_urgent_floor() {
        let size = StreamMemory::new(8, 4);
        let pool = StreamPool::new(StreamMemory::new(16, 8));
        let _live = pool.try_reserve(size).unwrap();
        assert_eq!(
            pool.try_reserve_leaving(size, size).unwrap_err(),
            StreamReserveError::Busy
        );
        let _floor = pool.try_reserve(size).unwrap();
        assert_eq!(pool.usage().reserved, pool.usage().limit);
    }

    #[test]
    fn overlapping_jobs_cannot_split_the_last_available_pair() {
        let size = StreamMemory::new(8, 4);
        let pool = StreamPool::new(StreamMemory::new(12, 8));
        let held = std::sync::Barrier::new(2);
        let counts = std::thread::scope(|s| {
            let reserve = || {
                let result = pool.try_reserve(size);
                held.wait();
                result
            };
            let worker = s.spawn(reserve);
            [reserve(), worker.join().unwrap()]
        });
        assert_eq!(counts.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(pool.usage().reserved, size);
        assert_eq!(pool.usage().deferred, 1);
        drop(counts);
        assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
    }

    #[test]
    fn cancelling_io_cannot_return_its_memory_or_install_a_stale_reply() {
        use crate::regions::{RegionId, RegionLoader, Regions};
        use std::time::{Duration, Instant};

        let cost = StreamMemory::new(8, 4);
        let pool = StreamPool::new(cost);
        let mut io = RegionLoader::with_payload(1.try_into().unwrap(), |_, owner| owner).unwrap();
        let mut slots = Regions::<StreamReservation>::new(1);
        let cell = RegionId { x: 0, z: 0 };
        let old = slots.request(cell).unwrap();
        assert!(
            io.try_start_with(old, pool.try_reserve(cost).unwrap())
                .unwrap()
        );
        assert!(slots.cancel(old));
        let new = slots.request(cell).unwrap();
        assert_eq!(
            pool.try_reserve(cost).unwrap_err(),
            StreamReserveError::Busy
        );
        let until = Instant::now() + Duration::from_secs(5);
        let (ticket, charge) = loop {
            if let Some(done) = io.try_finish().unwrap() {
                break done;
            }
            assert!(Instant::now() < until);
            std::thread::yield_now();
        };
        assert_eq!(pool.usage().reserved, cost);
        assert!(slots.publish(ticket, 1, || Ok::<_, ()>(charge)).is_err());
        slots.publish(new, 2, || pool.try_reserve(cost)).unwrap();
        let shared = Arc::new(slots.retire(new).unwrap());
        let other = shared.clone();
        drop(shared);
        assert_eq!(pool.usage().reserved, cost);
        std::thread::spawn(move || drop(other)).join().unwrap();
        assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
    }
}
