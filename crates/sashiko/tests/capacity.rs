//! One test in its own executable for process-wide accounting.
use sashiko::{
    capacity::{Capacity, Importance, Outcome, Pending},
    regions::{StreamBudget, StreamCost, StreamMemory, StreamPool, StreamReserveError},
};
use sashiko_heap::{CountingAllocator, HeapSnapshot};

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn prepared_admission_retry_retirement_and_reuse_are_heap_free() {
    let capacity = Capacity {
        initial: 4,
        limit: 32,
        peak_limit: 36,
    };
    let mut data = Vec::<u64>::with_capacity(capacity.initial);
    let grown = capacity
        .prepare(data.capacity(), 32, |n| data.try_reserve_exact(n))
        .unwrap();
    let cost = StreamMemory::new(64, 32);
    let pool = StreamPool::new(cost);
    let mut pending = Pending::new(Importance::Required);
    let before = HeapSnapshot::now();
    for n in 1..=grown {
        assert_eq!(
            capacity.prepare::<()>(grown, n, |_| unreachable!()),
            Ok(grown)
        );
        data.clear();
        data.extend(0..n as u64);
        std::hint::black_box(&data);
        let mut frame = StreamBudget::new(StreamCost {
            cpu_micros: 1,
            io_bytes: 32,
            ..Default::default()
        });
        let item = StreamCost {
            io_bytes: 1,
            cpu_micros: 2,
            ..Default::default()
        };
        assert_eq!(
            frame.admit(item, n as u64, Importance::Required),
            Ok(Outcome::Accepted)
        );
        let old = pool.try_reserve(cost).unwrap();
        pending.replace(cost);
        let take = |request: &mut StreamMemory| match pool.try_reserve(*request) {
            Ok(_) => Ok(true),
            Err(StreamReserveError::Busy) => Ok(false),
            Err(e) => Err(e),
        };
        assert_eq!(pending.poll(take), Ok(Some(Outcome::Blocked)));
        drop(old);
        assert_eq!(pending.poll(take), Ok(Some(Outcome::Accepted)));
        assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
    }
    let measured = HeapSnapshot::now().since(before);
    assert!(measured.is_allocation_free(), "{measured:?}");
    assert_eq!(pending.stats().pressure, 32);
}
