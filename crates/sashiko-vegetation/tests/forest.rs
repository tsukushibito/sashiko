#![cfg(feature = "renderer")]
//! One process-wide allocation counter. Exercise both sides of the bounded
//! worker handoff, including eviction, after the worker's first wakeup.
use sashiko_asset::Digest;
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_vegetation::{Vec3, forest::*};

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn moving_forest_uses_only_prepared_slots() -> std::io::Result<()> {
    let r = Digest::of(b"forest");
    let domain = Domain {
        origin: [0.; 2],
        side: 256.,
    };
    let proto = Prototype {
        center: [0., 4., 0.],
        size: [3., 8.],
        digest: r,
    };
    let items = (0..4096)
        .map(|i| Instance {
            id: i,
            root: [(i % 64) as f32 * 4., 0., (i / 64) as f32 * 4.],
            members: 1,
            scale: [1.; 3],
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let data = domain.cook(r, &[proto], &items, None)?;
    let mut budget = Budget::default();
    budget.pages.limit = 21;
    let mut forest = Forest::with_budget(Archive::from_bytes(data.bytes, r)?, budget)?;
    let mut walk = || {
        for x in [4., 245., 2560., 128., 4.] {
            let view = View::new(Vec3::new(x, 3., 0.), Vec3::Z, 1080, 1.);
            for _ in 0..80 {
                forest.update(view);
                let mut owners = 0;
                forest.draw(
                    view,
                    |_| Visibility::Caster,
                    |d| {
                        if d.casts_shadow {
                            owners += d.instance.members;
                        }
                    },
                );
                assert_eq!(owners, 4096);
                std::thread::yield_now();
            }
        }
        forest.stats().requests
    };
    let warm = walk();
    let before = HeapSnapshot::now();
    let count = walk();
    let heap = HeapSnapshot::now().since(before);
    assert!(count > warm);
    assert!(heap.is_allocation_free(), "{heap:?}");
    Ok(())
}
