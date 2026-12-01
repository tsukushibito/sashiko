#![cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
#[path = "support/display.rs"]
mod display;
#[path = "support/frame_canvas.rs"]
mod frame_canvas;
#[path = "../examples/support/output_assets.rs"]
mod output_assets;
use sashiko_renderer::{
    Renderer,
    canvas::{Layer, Paint},
    core::{graph::RasterRect, runtime::RuntimeConfig},
    material::{Materials, PbrParams},
    mesh::{MeshCapacity, MeshData, Meshes},
    pbr::{PbrVertex, Projection, ViewInput},
    pipeline::{
        CameraView, PipelineResult, RenderObject, SceneAssets, SceneInput, StandardConfig, ViewId,
    },
    unlit_forward::IDENTITY,
};
use std::time::Duration;
#[path = "../examples/support/validation.rs"]
mod validation;

/// Full-screen, uniform emissive receivers make the expected EV independent of
/// a particular histogram implementation. The red HUD patch is display-linear.
fn response(backend: RuntimeConfig) -> PipelineResult<()> {
    for technique in [
        sashiko_renderer::pipeline::Technique::Forward,
        sashiko_renderer::pipeline::Technique::Deferred,
    ] {
        check_camera(backend, technique)?;
    }
    Ok(())
}

fn check_camera(
    backend: RuntimeConfig,
    technique: sashiko_renderer::pipeline::Technique,
) -> PipelineResult<()> {
    let extent = [32, 32];
    let camera = CameraView {
        id: ViewId(0),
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
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let positions = [[-1., -1., 0.5], [-1., 3., 0.5], [3., -1., 0.5]];
    let vertices =
        positions.map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let mesh = meshes.create(MeshData::pbr(&vertices, &[0, 1, 2])?)?;
    let mut mats = Materials::default();
    let mut reference = Renderer::headless(
        backend,
        camera,
        SceneAssets::new(&mut meshes, &mut mats, &[])
            .with_pbr_shaders(output_assets::pbr(backend))
            .with_output_programs(output_assets::load(
                backend,
                sashiko_renderer::passes::output::SdrOutput::capture(false),
            )?),
    )?;
    assert!(reference.set_exposure_compensation(1.).is_err());
    validation::check_validation(reference.into_runtime()?)?;
    let mut objects = Vec::new();
    for y in [0.18, 1.44, 0.01125, 0., 128.] {
        let mut p = PbrParams::color([0., 0., 0., 1.]);
        p.factors.double_sided = true;
        p.factors.emissive_nits = [y; 3];
        objects.push(RenderObject::new(mesh, mats.create_pbr(p)?));
    }
    // A bright triangle covers roughly two percent of the image at the edge.
    let edge_vertices = [[0.55, 0.55, 0.1], [0.55, 1., 0.1], [1., 0.55, 0.1]]
        .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let edge = meshes.create(MeshData::pbr(&edge_vertices, &[0, 1, 2])?)?;
    objects.push(objects[0]);
    objects.push(RenderObject::new(edge, objects[4].material));
    for y in [262144.0, 0.25] {
        let mut p = PbrParams::color([0., 0., 0., 1.]);
        p.factors.double_sided = true;
        p.factors.emissive_nits = [y; 3];
        objects.push(RenderObject::new(mesh, mats.create_pbr(p)?));
    }
    let mut config = StandardConfig::new(extent);
    config.display = Some(Default::default());
    let format = backend.shader_format();
    let programs =
        sashiko_renderer::pipeline::GeometryPrograms::import(technique, format, false, |name| {
            Ok(std::fs::read(
                output_assets::root()
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )?)
        })?;
    let mut renderer = Renderer::headless_with_programs(
        backend,
        camera,
        config.clone(),
        programs,
        SceneAssets::new(&mut meshes, &mut mats, &objects)
            .with_pbr_shaders(output_assets::pbr(backend))
            .with_output_programs(output_assets::load(
                backend,
                sashiko_renderer::passes::output::SdrOutput::capture(false),
            )?)
            .with_display_programs(display::neutral(backend)?)
            .with_frame_canvas(frame_canvas::load(backend, false, true)?),
        1.try_into()?,
        |_| Ok(()),
    )?;
    for (material, dt, cut, locked, comp, expected) in [
        (0, 0., false, false, 0., 0.),
        (1, 0.25, false, false, 0., -0.75),
        (1, 1., false, true, 0., -0.75),
        (2, 0.5, false, false, 1., -0.25),
        (2, 0., true, false, 0., 4.),
        (3, 0.5, true, false, 0., 4.),
        (4, 0., true, false, 0., (0.18_f32 / 128.).log2()),
    ]
    .into_iter()
    .chain((1..=24).map(|i| {
        (
            0,
            0.0005,
            false,
            false,
            0.,
            (0.18_f32 / 128.).log2() + i as f32 * 0.0005,
        )
    })) {
        if cut {
            renderer.cut_camera(camera.camera)?;
        }
        renderer.lock_exposure(locked);
        renderer.set_exposure_compensation(comp)?;
        let mut frame = renderer.begin_frame()?;
        frame.set_display_delta(Duration::from_secs_f32(dt));
        frame.draw_scene(
            SceneInput::new(&meshes, &mats, &objects[material..=material]),
            1.,
        )?;
        frame.draw_overlay(&[Layer {
            rect: RasterRect::new(0, 0, 1, 1),
            clip: None,
            paint: Paint::Color([0.25, 0., 0., 1.]),
        }])?;
        let ticket = frame.capture_with_exposure()?;
        let mut rgba = [0; 32 * 32 * 4];
        assert!(renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(20))?);
        let measured = renderer.last_capture_exposure().unwrap();
        assert!(
            (measured.base_ev - expected).abs() < 0.008,
            "{material}: {measured:?} vs {expected}"
        );
        assert!((measured.effective_scale.log2() - expected - comp).abs() < 0.008);
        assert_eq!(&rgba[..4], &[137, 0, 0, 255]);
    }
    use sashiko_renderer::passes::output::ExposureMode;
    for (mode, expected) in [(ExposureMode::Fixed(2.), 2.), (ExposureMode::Auto, 0.)] {
        renderer.set_exposure_mode(mode)?;
        let mut frame = renderer.begin_frame()?;
        frame.set_display_delta(Duration::ZERO);
        frame.draw_scene(SceneInput::new(&meshes, &mats, &objects[..1]), 1.)?;
        let ticket = frame.capture_with_exposure()?;
        assert!(renderer.read_capture(&ticket, &mut [0; 32 * 32 * 4], Duration::from_secs(20))?);
        assert!((renderer.last_capture_exposure().unwrap().base_ev - expected).abs() < 0.008);
    }
    renderer.cut_camera(camera.camera)?;
    renderer.set_exposure_compensation(1.)?;
    let mut frame = renderer.begin_frame()?;
    frame.draw_scene(SceneInput::new(&meshes, &mats, &objects[5..7]), 1.)?;
    let ticket = frame.capture_with_exposure()?;
    let mut rgba = [0; 32 * 32 * 4];
    assert!(renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(20))?);
    assert!(
        rgba.as_chunks::<4>().0.iter().any(|p| p[0] > 245),
        "edge emitter must be visible"
    );
    // 0.18 gray at +1 EV enters Neutral at 0.36, leaves it at 0.32,
    // and encodes to 153 sRGB. This also checks the shader-side gain.
    assert!(rgba[4 * (16 * 32 + 16)].abs_diff(153) <= 1);
    let e = renderer.last_capture_exposure().unwrap();
    assert!(e.base_ev.abs() < 0.002 && (e.effective_scale - 2.).abs() < 0.004);
    // A value four times above binary16's maximum must retain the same gray as
    // its unscaled reference. This also exercises emissive storage in Deferred.
    renderer.set_exposure_compensation(0.)?;
    let mut center = Vec::new();
    for (index, ev) in [(7, -20.), (8, 0.)] {
        renderer.set_exposure_mode(ExposureMode::Fixed(ev))?;
        let mut frame = renderer.begin_frame()?;
        frame.draw_scene(SceneInput::new(&meshes, &mats, &objects[index..=index]), 1.)?;
        let ticket = frame.capture()?;
        assert!(renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(20))?);
        center.push(rgba[4 * (16 * 32 + 16)]);
    }
    assert!(
        center[1] > 100 && center[0].abs_diff(center[1]) <= 1,
        "{center:?}"
    );
    // A daylight cut must meter the physical emissive luminance on its first
    // frame, and retain it when the completed exposure becomes the storage gain.
    let daylight = sashiko_renderer::pbr::Sun::from_lux([0., 0., 1.], [1.; 3], 100_000.)?;
    renderer.set_exposure_mode(ExposureMode::Auto)?;
    let expected = (0.18_f32 / 262144.).log2();
    for _ in 0..2 {
        let mut frame = renderer.begin_frame()?;
        frame.set_display_delta(Duration::from_secs(1));
        frame.draw_scene(
            SceneInput::new(&meshes, &mats, &objects[7..8]).with_sun(daylight),
            1.,
        )?;
        let ticket = frame.capture_with_exposure()?;
        assert!(renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(20))?);
        let measured = renderer.last_capture_exposure().unwrap();
        assert!((measured.base_ev - expected).abs() < 0.02, "{measured:?}");
        assert!(rgba[4 * (16 * 32 + 16)].abs_diff(104) <= 2);
    }
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    mats.clear(&mut rt)?;
    validation::check_validation(rt)
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_response() -> PipelineResult<()> {
    response(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_response() -> PipelineResult<()> {
    response(RuntimeConfig::D3D12(Default::default()))
}
