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
// Move two coplanar emissive quads together across a stationary camera.
// The black side can only sample white through the object velocity. A cut
// or an identity change must remove that streak on the very next draw.
fn check_motion(backend: RuntimeConfig) -> PipelineResult<()> {
    use sashiko_renderer::{
        passes::{post::*, temporal},
        pbr::Transform,
        pipeline::Technique,
    };
    for technique in [
        Technique::Forward,
        Technique::ForwardPlus,
        Technique::Deferred,
    ] {
        let extent = [64, 64];
        let camera = CameraView {
            id: ViewId(0),
            extent,
            camera: ViewInput::new(
                [
                    [1., 0., 0., 0.],
                    [0., -1., 0., 0.],
                    [0., 0., 2., 1.],
                    [0., 0., -2., 0.],
                ],
                [0.; 3],
                [0., 0., 1.],
                [1., 2.],
                Projection::Perspective,
            )?,
        };
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 2,
            retired_mesh_versions: 0,
        })?;
        let mut mats = Materials::default();
        let mut objects = Vec::new();
        for (id, lo, hi, y) in [(0, -4., 0., 0.), (1, 0., 4., 1.)] {
            let mut params = PbrParams::color([0., 0., 0., 1.]);
            params.factors.double_sided = true;
            params.factors.emissive_nits = [y; 3];
            let positions = [[lo, -2., 1.5], [lo, 2., 1.5], [hi, -2., 1.5], [hi, 2., 1.5]];
            let vertices = positions
                .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
            let mesh = meshes.create(MeshData::pbr(&vertices, &[0, 1, 2, 2, 1, 3])?)?;
            objects.push(
                RenderObject::new(mesh, mats.create_pbr(params)?).with_motion(temporal::MotionId {
                    instance: id,
                    generation: 0,
                }),
            );
        }
        let mut config = StandardConfig::new(extent);
        config.display = Some(Default::default());
        let format = backend.shader_format();
        let read = |name: &str| -> PipelineResult<Vec<u8>> {
            Ok(std::fs::read(
                output_assets::root()
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )?)
        };
        let programs =
            sashiko_renderer::pipeline::GeometryPrograms::import(technique, format, false, read)?;
        let temporal =
            temporal::TemporalPrograms::atmosphere_only(format, &read(temporal::MOTION_MODULE)?)?
                .with_object_motion(
                format,
                &read("object_motion.vert")?,
                &read("object_motion.frag")?,
                2,
                &[],
            )?;
        let profile = PostProcessProfile::new(
            PostProcessSettings {
                auto_exposure: false,
                object_blur: 1.,
                shutter_degrees: 360.,
                ssr: 0.5,
                gtao: 0.5,
                vignette: 0.3,
                ..Default::default()
            },
            vec![],
        )?;
        let post = PostProcessPrograms::import(&profile, format, read)?;
        let mut renderer = Renderer::headless_with_programs(
            backend,
            camera,
            config,
            programs,
            SceneAssets::new(&mut meshes, &mut mats, &objects)
                .with_pbr_shaders(output_assets::pbr(backend))
                .with_output_programs(output_assets::load(
                    backend,
                    sashiko_renderer::passes::output::SdrOutput::capture(false),
                )?)
                .with_display_programs(display::neutral(backend)?)
                .with_temporal_programs(temporal)
                .with_post_programs(post)
                .with_frame_canvas(frame_canvas::load(backend, false, true)?),
            1.try_into()?,
            |_| Ok(()),
        )?;
        for (dx, cut, generation, blurred) in [
            (-0.5625, false, 0, false),
            (0., false, 0, true),
            (-0.5625, false, 0, true),
            (0., true, 0, false),
            (-0.5625, false, 0, true),
            (0., false, 1, false),
        ] {
            if cut {
                renderer.cut_camera(camera.camera)?;
            }
            for o in &mut objects {
                o.transform =
                    Transform::new([[1., 0., 0., dx], [0., 1., 0., 0.], [0., 0., 1., 0.]])?;
                o.motion.as_mut().unwrap().generation = generation;
            }
            let mut frame = renderer.begin_frame()?;
            frame.set_post_process(profile.camera([0.; 3]))?;
            frame.draw_scene(SceneInput::new(&meshes, &mats, &objects), 1.)?;
            frame.draw_overlay(&[Layer {
                rect: RasterRect::new(0, 0, 1, 1),
                clip: None,
                paint: Paint::Color([0.25, 0., 0., 1.]),
            }])?;
            let ticket = frame.capture_with_exposure()?;
            let mut rgba = [0; 64 * 64 * 4];
            assert!(renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(20))?);
            assert_eq!(&rgba[..4], &[137, 0, 0, 255]);
            let edge = if dx == 0. { 32 } else { 20 };
            let red = |x: usize| rgba[4 * (32 * 64 + x)];
            assert!(
                red(edge + 8) > 150 && red(edge - 8) < 5,
                "flat regions {:?} {:?}",
                red(edge + 8),
                red(edge - 8)
            );
            assert_eq!(
                red(edge - 1) > 25,
                blurred,
                "motion={dx}, cut={cut}, generation={generation}, pixel={}",
                red(edge - 1)
            );
        }
        let mut rt = renderer.into_runtime()?;
        meshes.release_gpu(&mut rt)?;
        mats.clear(&mut rt)?;
        validation::check_validation(rt)?;
    }
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_object_motion() -> PipelineResult<()> {
    check_motion(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_object_motion() -> PipelineResult<()> {
    check_motion(RuntimeConfig::D3D12(Default::default()))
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
