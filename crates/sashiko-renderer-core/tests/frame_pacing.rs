//! Pacing applies to GPU submissions even when the window cannot display them.
#![cfg(all(
    windows,
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]

#[path = "support/validation.rs"]
mod validation;

use sashiko_renderer_core::{
    PresentOutcome, PresentationConfig,
    graph::{GraphPool, ImageDesc},
    runtime::{ResourceClass, Runtime, RuntimeConfig, RuntimeLimits, WorkingSet},
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::{pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows},
    window::{Window, WindowId},
};

const WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Host(Option<Rc<Window>>);

impl ApplicationHandler for Host {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn about_to_wait(&mut self, active: &ActiveEventLoop) {
        if self.0.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Frame pacing test")
            .with_inner_size(PhysicalSize::new(128, 96));
        self.0 = Some(Rc::new(active.create_window(attrs).unwrap()));
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn exercise(config: RuntimeConfig, events: &mut EventLoop<()>, host: &mut Host) {
    let limits = RuntimeLimits {
        frames: 2,
        ..Default::default()
    };
    let desc = ImageDesc::rgba8(128, 96);
    let (mut rt, mut window) = Runtime::for_window(
        config,
        limits,
        WorkingSet {
            resources: &[ResourceClass::Image { desc, count: 2 }],
            ..Default::default()
        },
        Rc::clone(host.0.as_ref().unwrap()),
        PresentationConfig::default(),
    )
    .unwrap();
    window.prepare().unwrap();
    window.set_profiling(true).unwrap();
    let mut pool = GraphPool::new(limits.graph, 1).unwrap();
    let mut graph = pool.begin().unwrap();
    let color = graph.image("output", desc).unwrap();
    graph
        .upload_image("color", color, &vec![128; 128 * 96 * 4])
        .unwrap();
    graph.export_frame_image(color).unwrap();
    let graph = graph.compile().unwrap();

    let mut previous = None;
    let mut samples = 0;
    let mut presented = 0;
    for i in 0..8 {
        let budget = match i {
            0 | 7 => None,
            1..=3 => Some(Duration::ZERO),
            _ => Some(Duration::from_millis(2)),
        };
        if i != 0 {
            window.set_frame_pacing(budget);
        }
        // Keep the previous graph result outstanding until after presentation.
        let mut receipt = rt.submit(&graph).unwrap();
        window.queue_frame(&mut receipt).unwrap();
        let start = Instant::now();
        loop {
            let outcome = window.present_frame(&mut rt).unwrap();
            if budget.is_none() {
                assert_eq!(window.last_pacing_wait(), Duration::ZERO);
            }
            while window.take_profile().is_some() {
                samples += 1;
            }
            match outcome {
                PresentOutcome::Presented { .. } => {
                    presented += 1;
                    break;
                }
                PresentOutcome::NotReady => {
                    assert!(window.has_pending_frame());
                    events.pump_app_events(Some(Duration::from_millis(1)), host);
                    // DXGI may refuse a rendered image on an occluded desktop.
                    // Cancel the request and verify its GPU work retires once.
                    #[cfg(feature = "d3d12")]
                    if rt.as_d3d12().is_some() && start.elapsed() >= Duration::from_millis(50) {
                        window.discard_frame();
                        break;
                    }
                    assert!(start.elapsed() < WAIT, "paced presentation timed out");
                }
                other => panic!("unexpected outcome: {other:?}"),
            }
        }
        assert!(!window.has_pending_frame());
        if budget.is_some() {
            assert_eq!(samples, i, "each preceding submission must have retired");
        }
        if let Some(id) = previous.replace(receipt.id()) {
            drop(rt.wait_for_frame(id, WAIT).unwrap().unwrap());
        }
    }
    drop(rt.wait_for_frame(previous.unwrap(), WAIT).unwrap().unwrap());
    assert!(window.wait_idle(WAIT).unwrap());
    while window.take_profile().is_some() {
        samples += 1;
    }
    assert_eq!(samples, 8, "no lost or duplicated GPU submissions");
    eprintln!("{config:?}: {samples} submissions retired, {presented} presents accepted");
    assert!(window.close(WAIT).unwrap());
    drop(window);
    drop(host.0.take());
    validation::check_after_teardown(rt);
    eprintln!("Device teardown checked");
}

#[test]
#[ignore = "requires Windows and a hardware GPU for each selected backend"]
fn paced_image_retries_preserve_the_source_and_retire_each_submission_once() {
    let mut events = EventLoop::builder().with_any_thread(true).build().unwrap();
    for config in [
        #[cfg(feature = "vulkan")]
        RuntimeConfig::Vulkan(Default::default()),
        #[cfg(feature = "d3d12")]
        RuntimeConfig::D3D12(Default::default()),
    ] {
        let mut host = Host::default();
        let start = Instant::now();
        while host.0.is_none() {
            events.pump_app_events(Some(Duration::from_millis(10)), &mut host);
            assert!(start.elapsed() < WAIT, "window creation timed out");
        }
        exercise(config, &mut events, &mut host);
    }
}
