//! Keep the process-wide counter isolated from other tests and the renderer.
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_ui::widgets::{Axis, Element, Gauge, LayoutStyle, ProgressBar, Screen, Spinner};
use sashiko_ui::{
    Rect,
    canvas::{CanvasScaler, DpiAxis, DpiCurve},
};
use std::{sync::Arc, time::Duration};

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[test]
fn retained_updates_reuse_the_prepared_layout() {
    flex_repaint_and_movement();
    changing_indicators();
    resize_canvas();
}

fn resize_canvas() {
    let scaler = CanvasScaler {
        dpi_curve: Some(DpiCurve::new(DpiAxis::ShortestSide, &[(720, 1.25), (1080, 1.)]).unwrap()),
        ..CanvasScaler::default()
    };
    let before = HeapSnapshot::now();
    for step in 0..1024 {
        let canvas = scaler.resolve([1280 + step, 720 + step]).unwrap();
        let hud = canvas.region(Rect::xywh(8., 8., 96., 48.)).unwrap();
        std::hint::black_box(hud.to_logical([80., 40.]));
    }
    let delta = HeapSnapshot::now().since(before);
    assert!(delta.is_allocation_free(), "{delta:?}");
    println!("canvas={delta:?}");
}

fn flex_repaint_and_movement() {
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

fn changing_indicators() {
    let mut screen = Screen::<()>::with_capacity(4, 5 + Spinner::DRAWS);
    let size = [120., 60.];
    let elements = |step: u64| {
        [
            Element::panel(0, None, size, Axis::Column, [0.; 4]),
            Element::gauge(1, 0, [120., 10.], Gauge::new(100. - step as f32, 100.)),
            Element::progress_bar(2, 0, [120., 10.], ProgressBar::new(step as f32 / 100.)),
            Element::spinner(
                3,
                0,
                [40.; 2],
                Spinner::new(Duration::from_millis(step * 100)),
            ),
        ]
    };
    screen.update(&elements(0), size).unwrap();
    screen.paint();
    let before = HeapSnapshot::now();
    for step in 1..=100 {
        screen.update(&elements(step), size).unwrap();
        assert!(!screen.paint().draws().is_empty());
    }
    let delta = HeapSnapshot::now().since(before);
    assert!(delta.is_allocation_free(), "{delta:?}");
    println!("indicators={delta:?}");
}
