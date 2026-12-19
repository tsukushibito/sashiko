//! In-process heap counts without the libtest supervisor.
use sashiko_environment::{Environment, Keyframe, SECOND, Time, Weather, water::TerrainWater};
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_terrain::{
    DetailLevel, GridSpec, GroundRelief, HydrologyMap, TerrainDetail, TerrainSample,
    TerrainSnapshot,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

fn main() {
    if std::env::args_os().any(|arg| arg == "--list") {
        println!("terrain_water: test");
        return;
    }
    if std::env::args_os().any(|arg| arg == "--ignored" || arg == "--bench") {
        return;
    }
    let g = GridSpec {
        tiles: [4; 2],
        origin: [-256; 2],
        tile_cells: 128,
        spacing_mm: 500,
    }
    .try_into()
    .unwrap();
    let s = TerrainSnapshot::from_fn(g, 0, |p| {
        let [x, z] = g.world(p);
        let mut v = TerrainSample::soil(
            x.abs() * 0.07 - z * 0.018 + 0.3 * (x * 0.2).sin() * (z * 0.32).cos(),
        );
        if x.abs() <= 1. {
            v.river_depth = 0.15;
        }
        v
    })
    .unwrap();
    let map = Arc::new(HydrologyMap::build(&s, 4).unwrap());
    let env = Environment::new(
        Default::default(),
        [Keyframe {
            at: 0,
            weather: Weather {
                rain_mm_h: 86.,
                ..Default::default()
            },
        }],
    )
    .unwrap();
    let detail = TerrainDetail::sample(
        &s,
        600_000,
        |i| {
            let [x, z] = g.world(i);
            if (x + 6.).abs() < 2. && (z + 4.).abs() < 2. {
                DetailLevel::Quarter
            } else {
                DetailLevel::Base
            }
        },
        |v| {
            let [x, z] = v.world;
            let elevation = s.height([x, z]).unwrap();
            let rut = (0.08 - 0.35 * (x + 6.25).hypot(z + 4.25)).max(0.);
            GroundRelief {
                elevation: elevation - rut,
                compaction: 0.,
            }
        },
    )
    .unwrap();
    let network = Arc::new(detail.drainage(map.clone()).unwrap());
    assert!(!network.pools().is_empty());
    for (kind, mut water) in [
        ("coarse", TerrainWater::new(map, [0; 32], 0, 5).unwrap()),
        (
            "detailed",
            TerrainWater::detailed(network, [1; 32], 0, 5).unwrap(),
        ),
    ] {
        let mut d = [Duration::ZERO; 300];
        let saved = water.checkpoint().clone();
        let before = HeapSnapshot::now();
        for (i, t) in d.iter_mut().enumerate() {
            let clock = Instant::now();
            water
                .advance(&env.snapshot(Time {
                    weather: (i as u64 + 1) * 5 * SECOND,
                    ..Time::default()
                }))
                .unwrap();
            for j in 0..100 {
                std::hint::black_box(s.query([j as f32 * 0.22, -1.3]));
            }
            if kind == "detailed" {
                let coverage = water.soil_water().map(|s| s.coverage).sum::<f32>();
                assert!(coverage > 0.);
            }
            *t = clock.elapsed();
        }
        let totals = water.balance();
        let residual = totals.retained_m3() - water.stored_m3();
        water.restore(&saved).unwrap();
        let cost = HeapSnapshot::now().since(before);
        assert!(cost.is_allocation_free(), "{cost:?}");
        assert!(residual.abs() < 1e-6, "{residual}");
        d.sort_unstable();
        println!(
            "{kind} water 128x128 + 100 queries median={:?} p95={:?} residual={residual} {totals:?} {cost:?}",
            d[149], d[284]
        );
    }
}
