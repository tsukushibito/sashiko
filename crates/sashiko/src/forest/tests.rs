use super::*;
use sashiko_asset::Digest;
use std::time::{Duration, Instant};

fn data(side: u32) -> Vec<u8> {
    let trees = (0..side * side)
        .map(|i| Instance {
            id: i.into(),
            prototype: 0,
            members: 1,
            scale: [1.; 3],
            root: [(i % side) as f32 * 4. + 2., 0., (i / side) as f32 * 4. + 2.],
            ..Default::default()
        })
        .collect::<Vec<_>>();
    Domain {
        origin: [0.; 2],
        side: side as f32 * 4.,
    }
    .cook(
        Digest::of(b"v"),
        &[Prototype {
            center: [0., 6., 0.],
            size: [4., 12.],
            digest: Digest::of(b"p"),
        }],
        &trees,
        None,
    )
    .unwrap()
    .bytes
}

fn camera(x: f32) -> View {
    View::new(Vec3::new(x, 3., 4.), Vec3::Z, 1080, 1.)
}
fn archive(bytes: Vec<u8>) -> Archive {
    Archive::from_bytes(bytes, Digest::of(b"v")).unwrap()
}

fn check(f: &mut Forest, v: View) {
    f.update(v);
    let mut owners = 0;
    let mut visible = 0;
    let mut total = 0;
    f.draw(
        v,
        |_| Visibility::Caster,
        |draw| {
            let n = draw.instance.members as usize;
            if draw.casts_shadow {
                owners += n;
            }
            visible += n;
            total += 1;
        },
    );
    assert_eq!(
        owners,
        f.population(),
        "exactly one shadow owner per represented tree"
    );
    assert!((owners..=2 * owners).contains(&visible));
    assert!(total <= f.instance_capacity() * 2);
    assert!(f.stats.resident + f.stats.pending <= f.stats.slots);
    assert_eq!(
        f.stats.resident + f.stats.pending + f.free.len(),
        f.stats.slots
    );
}

#[test]
fn all_children_are_required_and_a_late_page_still_fades_for_fifteen_updates() {
    let mut f = Forest::prepare(archive(data(16))).unwrap();
    let root = f.nodes.len() - 1;
    assert_eq!(root, 4);
    let child = f.states[0].page.take();
    f.stats.resident -= 1;
    f.stats.pending += 1;
    let view = camera(1.);
    for _ in 0..20 {
        check(&mut f, view);
        assert_eq!(f.active.len(), 1);
        assert_eq!(f.states[root].phase, 0);
    }
    f.states[0].page = child;
    f.stats.resident += 1;
    f.stats.pending -= 1;
    for step in 1..=STEPS {
        check(&mut f, view);
        assert_eq!(f.states[root].phase, step);
        if step < STEPS {
            assert_eq!(f.active.len(), 5);
            assert_eq!(f.active[0].mix, Some((step * 17, true)));
            assert!(
                f.active[1..]
                    .iter()
                    .all(|a| a.mix == Some((step * 17, false)))
            );
        }
    }
    for step in (0..STEPS).rev() {
        check(&mut f, camera(5000.));
        assert_eq!(f.states[root].phase, step);
    }
}

#[test]
fn over_budget_root_is_rejected_and_impossible_detail_holds_the_parent() {
    let mut b = Budget::default();
    b.pages.limit = 0;
    assert!(Forest::with_budget(archive(data(16)), b.clone()).is_err());
    b.pages.limit = 5;
    b.per_frame.io_bytes = 1;
    let mut f = Forest::with_budget(archive(data(32)), b).unwrap();
    for _ in 0..30 {
        check(&mut f, camera(1.));
    }
    assert!(f.stats.deferred > 0);
    assert_eq!(f.stats.requests, 0);
    assert_eq!(f.stats.visible_pages, 1);
}

#[test]
fn corrupt_optional_page_stops_retrying_without_exposing_a_partial_set() {
    let mut bytes = data(16);
    let start = 40 + u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    bytes[start] ^= 1;
    let mut f = Forest::prepare(archive(bytes)).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while f.stats.failures < 4 {
        check(&mut f, camera(1.));
        assert_eq!(f.stats.visible_pages, 1);
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    for _ in 0..20 {
        check(&mut f, camera(1.));
    }
    assert_eq!(f.stats.requests, 3);
    let mut bad = data(16);
    *bad.last_mut().unwrap() ^= 1;
    assert!(Forest::prepare(archive(bad)).is_err());
}

#[test]
fn moving_budget_reaches_new_leaves_after_teleports_and_reclaims_cancelled_work() {
    let mut b = Budget::default();
    b.pages.limit = 25;
    let pool = b.pool.clone();
    let mut f = Forest::with_budget(archive(data(64)), b).unwrap();
    assert_eq!(pool.usage().reserved, f.memory());
    for x in [0., 10000., 255., 128., 1., 255., 1.] {
        let view = camera(x);
        let end = Instant::now() + Duration::from_secs(6);
        for _ in 0..200 {
            check(&mut f, view);
            std::thread::yield_now();
        }
        while f.stats.pending > 0
            || f.stats.transitions > 0
            || f.states.iter().any(|s| s.wanted && s.page.is_none())
        {
            check(&mut f, view);
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        if x < 256. {
            assert!(f.active.iter().any(|e| f.nodes[e.index].is_leaf()));
        } else {
            assert_eq!(f.stats.resident, 1);
        }
    }
    assert_eq!(f.stats.failures, 0);
    drop(f);
    assert_eq!(pool.usage().reserved, StreamMemory::ZERO);
}
