//! Keep the process-wide counter isolated from other tests and the renderer.
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_ui::widgets::{Axis, Element, LayoutStyle, Screen};
use std::sync::Arc;

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn retained_flex_repaint_and_movement_reuse_the_prepared_layout() {
    let mut screen = Screen::with_capacity(3, 3);
    let mut elements = [
        Element::panel(1, None, [240., 120.], Axis::Row, [1.; 4]),
        Element::button(2, 0, [64., 40.], 1, true),
        Element::button(3, 0, [24., 24.], 2, true),
    ];
    elements[0].style = Some(Arc::new(LayoutStyle {
        padding: [2.; 4],
        ..Default::default()
    }));
    elements[2].origin = Some([0., 48.]);
    let before = HeapSnapshot::now();
    screen.update(&elements, [240., 120.]).unwrap();
    let first = HeapSnapshot::now().since(before);
    let before = HeapSnapshot::now();
    screen.update(&elements, [300., 160.]).unwrap();
    let resize = HeapSnapshot::now().since(before);
    assert_eq!(screen.bounds(1).unwrap().min, [2.; 2]);
    let before = HeapSnapshot::now();
    for frame in 0..128 {
        elements[1] = Element::button(2, 0, [64., 40.], 1, frame % 2 == 0);
        elements[2].origin = Some([frame as f32, 48.]);
        screen.update(&elements, [300., 160.]).unwrap();
        assert_eq!(screen.bounds(2).unwrap().min[0], frame as f32);
        assert!(!screen.paint().draws().is_empty());
    }
    let steady = HeapSnapshot::now().since(before);
    assert!(!first.overflowed && !resize.overflowed);
    assert!(steady.is_allocation_free(), "{steady:?}");
    println!("first={first:?} resize={resize:?} steady={steady:?}");
}
