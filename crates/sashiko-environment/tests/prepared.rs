use sashiko_environment::*;
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_math::{Vec2, Vec3};
use std::hint::black_box;

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn update_query_and_retire_without_heap_requests() {
    let e = Environment::new(
        Settings {
            rain_band: Some(RainBand {
                origin: Vec2::ZERO,
                velocity: Vec2::new(1., 2.),
                half_width_m: 200.,
                extra_cover: 0.3,
            }),
            region: Some(Region {
                center: Vec2::ZERO,
                radius_m: 200.,
                temperature_delta_c: -0.5,
                humidity_delta: 0.1,
                extra_extinction_per_m: 0.001,
            }),
            ..Default::default()
        },
        [
            Keyframe {
                at: 0,
                weather: Weather::default(),
            },
            Keyframe {
                at: 100 * SECOND,
                weather: Weather {
                    wind: Vec2::new(2., 1.),
                    gust_mps: 4.,
                    turbulence_mps: 1.,
                    ..Default::default()
                },
            },
        ],
    )
    .unwrap();
    let mut previous = WindField::default();
    let points = [Vec3::X, Vec3::ZERO, Vec3::new(-270., 40., 12.)];
    let fixed = PreparedPoints::new(&e.snapshot(Time::default()), &points);
    let mut grid = water::WaterGrid::new(
        &e.snapshot(Time::default()),
        Vec2::ZERO,
        0.5,
        [5, 4],
        |_| (0., water::Receiver::open(water::Response::SOIL)),
    )
    .unwrap();
    let mut saved = [0.; 20];
    let mut samples = [Sample::default(); 3];
    let plan = sky::Sky {
        moons: vec![sky::Moon::default()],
        ..Default::default()
    }
    .prepare()
    .unwrap();
    let before = HeapSnapshot::now();
    for tick in 0..7201 {
        let snapshot = e.snapshot(Time::default().after(tick, Pace::REALTIME_60HZ));
        black_box(plan.at(&snapshot));
        black_box(snapshot.sample(Vec3::X * tick as f32));
        snapshot.sample_many(&points, &mut samples).unwrap();
        black_box(&samples);
        fixed.sample_into(&snapshot, &mut samples).unwrap();
        black_box(&samples);
        grid.advance(&snapshot).unwrap();
        let time = grid.save(&mut saved).unwrap();
        grid.restore(time, &saved).unwrap();
        black_box(grid.wetness(Vec2::new(0.5, 0.1)));
        black_box((
            snapshot.wind.uniforms(),
            previous.uniforms(),
            snapshot.front.plane(),
        ));
        previous = snapshot.wind;
    }
    assert_eq!(HeapSnapshot::now().since(before), HeapSnapshot::default());
}
