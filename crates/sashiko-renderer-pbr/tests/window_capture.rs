#![cfg(all(
    windows,
    feature = "window-capture",
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]

#[cfg(feature = "quality-capture")]
#[path = "window_capture/quality.rs"]
mod quality;

#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;

#[path = "support/display.rs"]
mod display;
#[path = "../../sashiko-renderer/tests/support/frame_canvas.rs"]
mod frame_canvas;
#[path = "../examples/support/output_assets.rs"]
mod output_assets;
use sashiko_renderer_core::{
    ImageFormat, PresentOutcome,
    capacity::RuntimeCapacityKind,
    graph::{RasterRect, SampleCount},
    runtime::{ExecutionError, RuntimeConfig},
};
use sashiko_renderer_pbr::{
    CapturePlane, PipelineResult, WindowRenderer, WindowRendererConfig,
    canvas::{Layer, Paint},
    material::Materials,
    mesh::{MeshCapacity, Meshes},
    passes::output::SdrOutput,
    pbr::{Projection, ViewInput},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    view::{CameraView, IDENTITY, ViewId},
};
use std::{
    num::NonZeroUsize,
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

#[derive(Default)]
struct Host(Option<Rc<Window>>);
impl ApplicationHandler for Host {
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.0.get_or_insert_with(|| {
            Rc::new(
                events
                    .create_window(
                        Window::default_attributes()
                            .with_title("Sashiko capture test")
                            .with_inner_size(PhysicalSize::new(160, 100)),
                    )
                    .unwrap(),
            )
        });
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

const WAIT: Duration = Duration::from_secs(20);

#[test]
fn half_float_capture_preserves_every_srgb_code() -> PipelineResult<()> {
    // Decode in double precision, as if sampling an sRGB texture into a
    // linear render target. Even codes 1 through 6 must survive the trip.
    let mut bytes = Vec::new();
    for code in 0..=255u8 {
        let v = f64::from(code) / 255.;
        let linear = if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
        for channel in [linear, 0., 1., 1.] {
            bytes.extend(half::f16::from_f64(channel).to_le_bytes());
        }
    }
    let capture = sashiko_renderer_pbr::WindowCapture {
        tag: 0,
        extent: [256, 1],
        plane: CapturePlane::DisplayColor,
        exposure: None,
        format: ImageFormat::Rgba16Float,
        bytes: &bytes,
        scene_depth: None,
        #[cfg(feature = "quality-capture")]
        quality: None,
    };
    let mut rgb = [0; 256 * 3];
    capture.copy_srgb8(&mut rgb)?;
    for (code, pixel) in (0..=255u8).zip(rgb.as_chunks::<3>().0) {
        assert_eq!(*pixel, [code, 0, 255]);
    }
    Ok(())
}

#[test]
#[ignore = "requires native GPUs for the configured backends"]
fn film_and_scaled_scene_depth_keep_their_native_readback_layouts() -> PipelineResult<()> {
    for backend in [
        #[cfg(feature = "vulkan")]
        RuntimeConfig::Vulkan(Default::default()),
        #[cfg(feature = "d3d12")]
        RuntimeConfig::D3D12(Default::default()),
    ] {
        let extent = [32, 16];
        let camera = CameraView {
            id: ViewId(1),
            extent,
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
        use sashiko_renderer_pbr::passes::output::FilmProgram;
        let config = StandardConfig::new(extent);
        let format = backend.shader_format();
        let film = FilmProgram::import(
            format,
            &std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../crates/sashiko-renderer-pbr/standard-shaders")
                    .join(format.asset_directory())
                    .join(format!("{}.{}", FilmProgram::MODULE, format.extension())),
            )?,
        )?;
        let mut renderer = sashiko_renderer_pbr::Renderer::headless_configured(
            backend,
            camera,
            config,
            SceneAssets::new(&mut meshes, &mut materials, &[])
                .with_frame_canvas(frame_canvas::load(backend, true, true)?)
                .with_pbr_shaders(output_assets::pbr(backend)?)
                .with_output_programs(output_assets::load(
                    backend,
                    sashiko_renderer_pbr::passes::output::SdrOutput::capture(false),
                )?)
                .with_film_program(film),
            NonZeroUsize::MIN,
            |_| Ok(()),
        )?;
        for scene in [[12, 8], [128, 80]] {
            renderer.set_scene_extent(
                Some(scene),
                SceneAssets::new(&mut meshes, &mut materials, &[]),
            )?;
            let mut f = renderer.begin_frame()?;
            f.draw_scene(SceneInput::new(&meshes, &materials, &[]), 1.)?;
            let depth = f.capture_depth()?;
            assert_eq!(depth.extent(), scene);
            let mut values = vec![0; (scene[0] * scene[1] * 4) as usize];
            assert!(renderer.read_capture(&depth, &mut values, WAIT)?);
            assert!(
                values
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|v| f32::from_le_bytes(*v) == 1.)
            );
            let mut f = renderer.begin_linear_frame()?;
            f.draw_overlay(&[Layer {
                rect: RasterRect::new(0, 0, extent[0], extent[1]),
                clip: None,
                paint: Paint::Color([2., 0., 0., 1.]),
            }])?;
            let film = f.capture_linear()?;
            assert_eq!(film.extent(), extent);
            let mut linear = vec![0; (extent[0] * extent[1] * 8) as usize];
            assert!(renderer.read_capture(&film, &mut linear, WAIT)?);
            // Binary16 encodes 2.0 as 0x4000 and 1.0 as 0x3c00.
            assert!(
                linear
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .all(|v| v == &[0, 64, 0, 0, 0, 0, 0, 60])
            );
        }
        validation::check_validation(renderer.into_runtime()?)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires a Windows desktop and the selected native GPUs"]
fn captured_presenter_input_survives_resize_and_slot_pressure() -> PipelineResult<()> {
    let mut events = EventLoop::builder().with_any_thread(true).build()?;
    for backend in [
        #[cfg(feature = "vulkan")]
        RuntimeConfig::Vulkan(Default::default()),
        #[cfg(feature = "d3d12")]
        RuntimeConfig::D3D12(Default::default()),
    ] {
        #[cfg(feature = "quality-capture")]
        quality::exercise(&mut events, backend)?;
        let rgba8 = SdrOutput::display(false);
        for (samples, plane, initial_capture, output) in [
            (SampleCount::X4, CapturePlane::DisplayColor, true, rgba8),
            (SampleCount::X4, CapturePlane::DisplayColor, false, rgba8),
            (SampleCount::X1, CapturePlane::SceneDepth, false, rgba8),
            (SampleCount::X1, CapturePlane::SceneDepth, true, rgba8),
            (SampleCount::X1, CapturePlane::DisplayAndDepth, true, rgba8),
            (SampleCount::X1, CapturePlane::DisplayAndDepth, false, rgba8),
            (
                SampleCount::X1,
                CapturePlane::DisplayColor,
                true,
                SdrOutput::display_f16(false),
            ),
            (
                SampleCount::X1,
                CapturePlane::DisplayAndDepth,
                false,
                SdrOutput::display_f16(true),
            ),
        ] {
            let mut host = Host::default();
            let deadline = Instant::now() + WAIT;
            while host.0.is_none() {
                events.pump_app_events(Some(Duration::ZERO), &mut host);
                assert!(Instant::now() < deadline);
            }
            let window = host.0.as_ref().unwrap().clone();
            let mut meshes = Meshes::new(MeshCapacity {
                meshes: 1,
                retired_mesh_versions: 1,
            })?;
            let mut materials = Materials::default();
            let extent: [u32; 2] = window.inner_size().into();
            let camera = CameraView {
                id: ViewId(1),
                extent,
                camera: ViewInput::new(
                    IDENTITY,
                    [0., 0., -1.],
                    [0., 0., 1.],
                    [1., 2.],
                    Projection::Orthographic,
                )?,
            };
            let mut config = StandardConfig::new(extent);
            config.samples = samples;
            config.fxaa = output.fxaa;
            let mut window_config = WindowRendererConfig::new(NonZeroUsize::MIN);
            window_config.capture = initial_capture.then_some(plane);
            if initial_capture && plane == CapturePlane::SceneDepth {
                // The depth readback can be larger than the presented frame.
                window_config.scene_extent = Some([extent[0] + 3, extent[1] + 1]);
            }
            if samples == SampleCount::X1 {
                window_config.frames_in_flight = 2.try_into()?;
                window_config.presentation.max_frames = 1;
            }
            let full = sashiko_renderer_pbr::RenderScale::default();
            let initial = if plane == CapturePlane::DisplayAndDepth {
                sashiko_renderer_pbr::RenderScale::percent(50)?
            } else {
                full
            };
            let mut r = WindowRenderer::new_configured(
                window.clone(),
                backend,
                camera,
                config,
                SceneAssets::new(&mut meshes, &mut materials, &[])
                    .with_render_scale(initial)
                    .with_render_scale_options(&[full])
                    .with_display_programs(display::neutral(backend)?)
                    .with_pbr_shaders(output_assets::pbr(backend)?)
                    .with_output_programs(output_assets::load(backend, output)?)
                    .with_frame_canvas(frame_canvas::load(backend, true, true)?),
                window_config,
                |_| Ok(()),
            )?;
            assert_eq!(r.capture_available(), initial_capture);
            if !initial_capture {
                r.prepare_capture(
                    SceneAssets::new(&mut meshes, &mut materials, &[]),
                    plane == CapturePlane::DisplayAndDepth,
                )?;
            }
            if let Some(size) = window_config.scene_extent {
                assert_eq!(r.render_extent(), size);
                assert!(r.set_render_scale(full).is_err());
            } else {
                assert_eq!(r.render_extent(), initial.extent(extent));
                r.set_render_scale(full)?;
                assert_eq!(r.render_extent(), extent);
            }
            assert_eq!(
                r.runtime_info().limits().frames,
                window_config.frames_in_flight.get()
            );
            if samples == SampleCount::X4 {
                assert!(
                    r.draw_with_capture(0, CapturePlane::SceneDepth, |_| panic!(
                        "unsupported depth"
                    ))
                    .is_err()
                );
            } else {
                r.set_profiling(true)?;
            }
            for (index, size) in [extent, [192, 112]].into_iter().enumerate() {
                let deadline = Instant::now() + WAIT;
                if index > 0 {
                    let _ = window.request_inner_size(PhysicalSize::<u32>::from(size));
                    while <[u32; 2]>::from(window.inner_size()) != size {
                        events.pump_app_events(Some(Duration::ZERO), &mut host);
                        assert!(Instant::now() < deadline);
                    }
                    r.resize(size, SceneAssets::new(&mut meshes, &mut materials, &[]))?;
                    // Old pixels remain readable at their original dimensions after resize.
                    let image = r.take_capture()?.expect("first capture");
                    let first_extent = window_config.scene_extent.unwrap_or(extent);
                    assert_eq!((image.tag, image.extent), (0, first_extent));
                    assert_eq!(image.plane, plane);
                    if plane == CapturePlane::DisplayAndDepth {
                        let (size, depth) = image.scene_depth.expect("same-frame D32");
                        assert_eq!(extent, size);
                        assert_eq!(depth.len(), (size[0] * size[1] * 4) as usize);
                        assert!(
                            depth
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .all(|v| f32::from_le_bytes(*v) == 1.0)
                        );
                    } else {
                        assert!(image.scene_depth.is_none());
                    }
                    if plane == CapturePlane::SceneDepth {
                        assert_eq!(image.format, ImageFormat::Depth32Float);
                        assert_eq!(
                            image.bytes.len(),
                            first_extent[0] as usize * first_extent[1] as usize * 4
                        );
                        assert!(
                            image
                                .bytes
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .all(|v| f32::from_le_bytes(*v) == 1.0)
                        );
                    } else {
                        assert_eq!(image.format, output.format());
                        let count = (first_extent[0] * first_extent[1]) as usize;
                        let mut rgb = vec![0; count * 3];
                        assert!(image.copy_srgb8(&mut rgb[1..]).is_err());
                        image.copy_srgb8(&mut rgb)?;
                        assert_eq!(&rgb[rgb.len() - 3..], &[0, 0, 255]);
                        if image.format == ImageFormat::Rgba16Float {
                            assert_eq!(image.bytes.len(), count * 8);
                            // These two dark channels would both round to zero in linear RGBA8.
                            assert_eq!(&rgb[..3], &[137, 3, 5]);
                        } else {
                            assert_eq!(image.bytes.len(), count * 4);
                            assert_eq!(&rgb[..3], &[137, 0, 0]);
                            assert_eq!(&image.bytes[..4], &[64, 0, 0, 255]);
                            assert_eq!(&image.bytes[image.bytes.len() - 4..], &[0, 0, 255, 255]);
                        }
                    }
                    if let Some(exact) = window_config.scene_extent {
                        assert_eq!(r.render_extent(), exact);
                        r.set_scene_extent(
                            None,
                            SceneAssets::new(&mut meshes, &mut materials, &[]),
                        )?;
                        assert_eq!(r.render_extent(), size);
                    }
                }
                let mut draws = 0;
                loop {
                    events.pump_app_events(Some(Duration::ZERO), &mut host);
                    let outcome = if r.capture_available() {
                        r.draw_with_capture(index as u64, plane, |f| {
                            draws += 1;
                            f.draw_scene(SceneInput::new(&meshes, &materials, &[]), 1.)?;
                            f.draw_overlay(&[
                                Layer {
                                    rect: RasterRect::new(0, 0, size[0], size[1] / 2),
                                    clip: None,
                                    paint: Paint::Color([0.25, 0.001, 0.0015, 1.]),
                                },
                                Layer {
                                    rect: RasterRect::new(0, size[1] / 2, size[0], size[1] / 2),
                                    clip: None,
                                    paint: Paint::Color([0., 0., 1., 1.]),
                                },
                            ])?;
                            Ok(())
                        })?
                    } else {
                        r.draw(|_| panic!("present retry must reuse the accepted image"))?
                    };
                    if matches!(outcome, PresentOutcome::Presented { .. }) {
                        break;
                    }
                    assert!(Instant::now() < deadline, "presentation timed out");
                }
                assert_eq!(draws, 1);
                assert!(
                    r.draw_with_capture(9, plane, |_| panic!("slot occupied"))
                        .is_err()
                );
                if index == 0 && samples == SampleCount::X1 {
                    retry_with_one_presentation_slot(
                        &mut r,
                        &mut events,
                        &mut host,
                        SceneInput::new(&meshes, &materials, &[]),
                    )?;
                    r.set_profiling(false)?;
                }
            }
            // Shut down with the second readback still owned by the renderer.
            validation::check_validation(r.into_runtime()?)?;
        }
    }
    Ok(())
}

fn retry_with_one_presentation_slot(
    r: &mut WindowRenderer,
    events: &mut EventLoop<()>,
    host: &mut Host,
    scene: SceneInput<'_>,
) -> PipelineResult<()> {
    // One unread presentation sample fills the single slot. A second Graph
    // can still submit. Draining the sample must unblock that same image.
    assert!(r.wait_idle(WAIT)?);
    assert!(r.pending_draws().next().is_none());
    let mut paced = 0;
    let err = r
        .draw_with_pacing(
            |f| {
                f.draw_scene(scene, 1.)?;
                Ok(())
            },
            || paced += 1,
        )
        .unwrap_err();
    assert_eq!(paced, 1);
    assert_eq!(
        err.downcast_ref::<ExecutionError>()
            .and_then(ExecutionError::capacity)
            .map(|limit| limit.resource),
        Some(RuntimeCapacityKind::TimingSamples),
        "{err}"
    );
    let last_use = r
        .pending_draws()
        .next_back()
        .expect("scene accepted before retry");
    assert!(r.take_presentation_profile().is_some());
    let deadline = Instant::now() + WAIT;
    loop {
        events.pump_app_events(Some(Duration::ZERO), host);
        match r.draw_with_pacing(
            |_| panic!("queued image was lost"),
            || panic!("paced a retry"),
        )? {
            PresentOutcome::Presented { .. } => {
                assert!(r.wait_idle(WAIT)?);
                assert!(!r.pending_draws().any(|id| id == last_use));
                return Ok(());
            }
            PresentOutcome::NotReady => assert!(Instant::now() < deadline),
            other => panic!("unexpected retry outcome {other:?}"),
        }
    }
}
