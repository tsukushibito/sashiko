#![cfg(all(
    windows,
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]
#[path = "support/display.rs"]
mod display;
#[path = "../examples/support/output_assets.rs"]
mod output_assets;
use sashiko_renderer_pbr::WindowRenderer;
#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;
use sashiko_renderer_core::{PresentOutcome, runtime::RuntimeConfig};
use sashiko_renderer_pbr::{
    PipelineResult,
    material::Materials,
    mesh::{MeshCapacity, Meshes},
    pbr::{Projection, ViewInput},
    pipeline::{AssetPreparation, SceneAssets, SceneInput},
    view::{CameraView, IDENTITY, ViewId},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    event_loop::EventLoop,
    platform::{pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows},
    window::{Window, WindowId},
};

#[derive(Default)]
struct Host(Option<Arc<Window>>);
impl ApplicationHandler for Host {
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.0.get_or_insert_with(|| {
            Arc::new(
                events
                    .create_window(
                        Window::default_attributes()
                            .with_title("Window lifecycle test")
                            .with_inner_size(PhysicalSize::new(128, 96)),
                    )
                    .unwrap(),
            )
        });
    }
}

#[test]
#[ignore = "requires a Windows desktop and a real GPU"]
fn present_before_and_after_suspension_and_resize() -> PipelineResult<()> {
    let mut events = EventLoop::builder().with_any_thread(true).build()?;
    for config in [
        #[cfg(feature = "vulkan")]
        RuntimeConfig::Vulkan(Default::default()),
        #[cfg(feature = "d3d12")]
        RuntimeConfig::D3D12(Default::default()),
    ] {
        let mut host = Host::default();
        let deadline = Instant::now() + Duration::from_secs(20);
        while host.0.is_none() {
            events.pump_app_events(Some(Duration::from_millis(1)), &mut host);
            assert!(Instant::now() < deadline, "window creation timed out");
        }
        let window = host.0.as_ref().unwrap().clone();
        let extent = window.inner_size();
        let camera = CameraView {
            id: ViewId(1),
            extent: [extent.width, extent.height],
            camera: ViewInput::new(
                IDENTITY,
                [0., 0., -1.],
                [0., 0., 1.],
                [1., 2.],
                Projection::Orthographic,
            )?,
        };
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })?;
        let mut materials = Materials::default();
        let mut view = WindowRenderer::new(
            Arc::clone(&window),
            config,
            camera,
            SceneAssets::new(&mut meshes, &mut materials, &[])
                .with_display_programs(display::neutral(config)?)
                .with_pbr_shaders(output_assets::pbr(config)?)
                .with_output_programs(output_assets::load(
                    config,
                    sashiko_renderer_pbr::passes::output::SdrOutput::display(false),
                )?),
        )?;
        let diffuse = sashiko_renderer_pbr::pbr::BakedLighting::uniform([[0.4; 3]])?;
        let lighting = view.load_probe_lighting(sashiko_renderer_pbr::pipeline::ProbeLighting {
            diffuse: Some(&diffuse),
            ..Default::default()
        })?;
        let mut presented = 0;
        let mut resized = false;
        let mut streaming_ready = false;
        while presented < 6 {
            if presented >= 2 && !streaming_ready {
                streaming_ready = view
                    .replace_asset_reservations(
                        "streaming texture",
                        &[],
                        &[sashiko_renderer_core::graph::ImageDesc::rgba8(7, 3)],
                        &[],
                    )?
                    .is_ready();
            }
            if presented == 3 && !resized {
                window.set_minimized(true);
                view.resize([0, 0], SceneAssets::new(&mut meshes, &mut materials, &[]))?;
                loop {
                    events.pump_app_events(Some(Duration::from_millis(1)), &mut host);
                    match view.draw(|_| panic!("drawing while suspended"))? {
                        PresentOutcome::Suspended => break,
                        PresentOutcome::NotReady | PresentOutcome::Recreated => {}
                        other => panic!("unexpected minimized result: {other:?}"),
                    }
                    assert!(Instant::now() < deadline, "suspension timed out");
                }
                window.set_minimized(false);
                let requested = PhysicalSize::new(160, 112);
                let _ = window.request_inner_size(requested);
                while window.inner_size() != requested {
                    events.pump_app_events(Some(Duration::from_millis(1)), &mut host);
                    assert!(Instant::now() < deadline, "resize timed out");
                }
                view.resize(
                    [160, 112],
                    SceneAssets::new(&mut meshes, &mut materials, &[]),
                )?;
                resized = true;
            }
            events.pump_app_events(Some(Duration::from_millis(1)), &mut host);
            match view.draw(|frame| {
                frame.draw_scene(
                    SceneInput::new(&meshes, &materials, &[]).with_baked_lighting(&lighting, 0.),
                    1.,
                )?;
                Ok(())
            })? {
                PresentOutcome::Presented { .. } => presented += 1,
                PresentOutcome::NotReady | PresentOutcome::Recreated => {}
                other => panic!("unexpected presentation outcome: {other:?}"),
            }
            assert!(Instant::now() < deadline, "presentation timed out");
        }
        assert!(streaming_ready, "window starved the stream reservation");
        assert!(view.take_graph_profile().is_none());
        assert!(view.take_presentation_profile().is_none());
        // Consume only retired graph intervals while presentation stays
        // fully asynchronous. Pending presents must not need timing slots.
        view.set_graph_profiling(true)?;
        let mut submitted = 0;
        let mut timed = 0;
        while submitted < 12 {
            events.pump_app_events(Some(Duration::from_millis(1)), &mut host);
            if matches!(
                view.draw(|f| {
                    f.draw_scene(SceneInput::new(&meshes, &materials, &[]), 1.)?;
                    Ok(())
                })?,
                PresentOutcome::Presented { .. }
            ) {
                submitted += 1;
            }
            while let Some(sample) = view.take_graph_profile() {
                assert!(matches!(
                    sample.gpu,
                    sashiko_renderer_core::GpuTiming::Available { .. }
                ));
                timed += 1;
            }
            assert!(Instant::now() < deadline, "asynchronous timing timed out");
        }
        assert!(view.wait_idle(Duration::from_secs(5))?);
        while view.take_graph_profile().is_some() {
            timed += 1;
        }
        assert_eq!(timed, submitted);
        assert!(view.take_presentation_profile().is_none());
        view.set_profiling(true)?;
        loop {
            events.pump_app_events(Some(Duration::from_millis(1)), &mut host);
            if matches!(
                view.draw(|f| {
                    f.draw_scene(SceneInput::new(&meshes, &materials, &[]), 1.)?;
                    Ok(())
                })?,
                PresentOutcome::Presented { .. }
            ) {
                break;
            }
            assert!(Instant::now() < deadline, "profiled presentation timed out");
        }
        assert!(view.wait_idle(Duration::from_secs(5))?);
        assert!(matches!(
            view.take_graph_profile().unwrap().gpu,
            sashiko_renderer_core::GpuTiming::Available { .. }
        ));
        assert!(matches!(
            view.take_presentation_profile().unwrap().gpu,
            sashiko_renderer_core::GpuTiming::Available { .. }
        ));
        assert!(view.take_graph_profile().is_none());
        assert!(view.take_presentation_profile().is_none());
        view.set_profiling(false)?;
        drop(lighting);
        validation::check_validation(view.into_runtime()?)?;
    }
    Ok(())
}
