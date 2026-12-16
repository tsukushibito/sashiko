use super::*;
use crate::regions::{StreamMemory, StreamPool};

#[test]
fn explicit_preparation_checks_both_limits_and_reuses_a_successful_grow() {
    let budget = Capacity {
        initial: 4,
        limit: 10,
        peak_limit: 12,
    };
    let mut calls = Vec::new();
    let mut prepare = |n| {
        calls.push(n);
        Ok::<_, ()>(())
    };
    let initial = budget.prepare(0, 1, &mut prepare).unwrap();
    assert_eq!(initial, 4);
    assert_eq!(
        budget.prepare(initial, 11, &mut prepare),
        Err(ChangeError::Limit {
            required: 11,
            limit: 10
        })
    );
    assert_eq!(
        budget.prepare(initial, 9, &mut prepare),
        Err(ChangeError::Peak {
            current: 4,
            replacement: 9,
            limit: 12
        })
    );
    assert_eq!(
        budget.prepare(initial, 8, |_| Err("busy")),
        Err(ChangeError::Prepare("busy"))
    );
    let grown = budget.prepare(initial, 8, &mut prepare).unwrap();
    assert_eq!(budget.prepare(grown, 5, &mut prepare), Ok(8));
    assert_eq!(calls, [4, 8]);
    let huge = Capacity {
        initial: 0,
        limit: usize::MAX,
        peak_limit: usize::MAX,
    };
    assert!(matches!(
        huge.prepare::<()>(1, usize::MAX, |_| unreachable!()),
        Err(ChangeError::Peak { .. })
    ));
}

#[test]
fn retries_preserve_the_cursor_and_only_consume_input_once() {
    for (importance, expected) in [
        (Importance::Required, Outcome::Blocked),
        (Importance::Deferrable, Outcome::Deferred),
    ] {
        let mut slot = Pending::new(importance);
        slot.replace(0);
        let mut applied = 0;
        for i in 0..3 {
            let outcome = slot
                .poll::<()>(|cursor| {
                    assert_eq!(*cursor, i);
                    *cursor += 1;
                    if i < 2 {
                        return Ok(false);
                    }
                    applied += 1;
                    Ok(true)
                })
                .unwrap();
            assert_eq!(
                outcome,
                Some(if i < 2 { expected } else { Outcome::Accepted })
            );
        }
        assert_eq!(slot.poll::<()>(|_| unreachable!()), Ok(None));
        assert_eq!(slot.stats().pressure, 2);
        assert_eq!(applied, 1);
    }
}

#[test]
fn stale_skipped_and_permanently_failed_requests_release_their_reservations() {
    let cost = StreamMemory::new(42, 8);
    let pool = StreamPool::new(cost);
    for importance in [
        Importance::Optional,
        Importance::Deferrable,
        Importance::Required,
    ] {
        let mut slot = Pending::new(importance);
        slot.replace(pool.try_reserve(cost).unwrap());
        let result = slot.poll::<()>(|_| Ok(false)).unwrap();
        if importance == Importance::Optional {
            assert_eq!(result, Some(Outcome::Skipped));
            assert_eq!(slot.poll::<()>(|_| unreachable!()), Ok(None));
        } else {
            assert_eq!(pool.usage().reserved, cost);
            slot.cancel();
            assert_eq!(slot.stats().cancelled, 1);
        }
        assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
        slot.replace(pool.try_reserve(cost).unwrap());
        assert_eq!(slot.poll(|_| Err("invalid")), Err("invalid"));
        assert_eq!(slot.poll::<()>(|_| unreachable!()), Ok(None));
        assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
    }
}

#[test]
fn cancelling_a_slot_does_not_revoke_an_accepted_owner() {
    let cost = StreamMemory::new(1, 2);
    let pool = StreamPool::new(cost);
    let mut slot = Pending::new(Importance::Deferrable);
    slot.replace(Some(pool.try_reserve(cost).unwrap()));
    let mut submitted = None;
    let outcome = slot.poll::<()>(|lease| {
        submitted = lease.take();
        Ok(true)
    });
    assert_eq!(outcome, Ok(Some(Outcome::Accepted)));
    slot.cancel();
    assert_eq!(pool.usage().reserved, cost);
    assert_eq!(slot.stats().cancelled, 0);
    drop(submitted);
    assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
}

#[cfg(feature = "capacity-diagnostics")]
#[test]
fn live_growth_and_slow_changes_are_independent() {
    let mut monitor = ChangeMonitor::default();
    let target = Duration::from_micros(1200);
    monitor.observe("change", Some((4, 8, 8)), target, target);
    assert_eq!((monitor.growth.count, monitor.slow.count), (1, 0));
    for elapsed in [1800, 2200, 1201] {
        monitor.observe(
            "change",
            Some((8, 5, 8)),
            Duration::from_micros(elapsed),
            target,
        );
    }
    assert_eq!((monitor.growth.count, monitor.growth.maximum), (1, 8));
    assert_eq!((monitor.slow.count, monitor.slow.maximum), (3, 2200));
}
