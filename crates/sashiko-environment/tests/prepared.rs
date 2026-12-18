use sashiko_environment::*;
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_math::{Vec2, Vec3};
use std::hint::black_box;

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn update_query_and_retire_without_heap_requests() {
    let e = Environment::new(
        Settings::default(),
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
    let before = HeapSnapshot::now();
    for tick in 0..7201 {
        let snapshot = e.snapshot(Time::default().after(tick, Pace::REALTIME_60HZ));
        black_box(snapshot.sample(Vec3::X * tick as f32));
        black_box(snapshot.wind.uniforms());
    }
    assert_eq!(HeapSnapshot::now().since(before), HeapSnapshot::default());
}
