#![cfg(feature = "intro")]

use sashiko::intro::Intro;
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use std::time::Duration;

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn intro_uses_only_the_prepared_surface() {
    let mut intro = Intro::new([640, 360]);
    let before = HeapSnapshot::now();
    for n in 0..=168 {
        let frame = intro.draw(Duration::from_secs_f64(n as f64 / 60.));
        assert_eq!(frame.len(), 640 * 360);
        assert_eq!(frame[0], 0xff000000);
        std::hint::black_box(frame);
    }
    assert_eq!(HeapSnapshot::now().since(before), HeapSnapshot::default());
}
