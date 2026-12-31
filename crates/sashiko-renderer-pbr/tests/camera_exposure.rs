#![cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
#[path = "support/display.rs"]
mod display;
#[path = "camera_exposure/film.rs"]
mod film;
#[path = "../../sashiko-renderer/tests/support/frame_canvas.rs"]
mod frame_canvas;
#[path = "../examples/support/output_assets.rs"]
mod output_assets;
use sashiko_renderer_pbr::{
    PipelineResult, Renderer,
    canvas::{Layer, Paint},
    core::{graph::RasterRect, runtime::RuntimeConfig},
    material::{Materials, graph},
    mesh::{MeshCapacity, MeshData, Meshes},
    pbr::{PbrVertex, Projection, ViewInput},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    view::{CameraView, IDENTITY, ViewId},
};
use std::time::Duration;
#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;

/// Full-screen, uniform emissive receivers make the expected EV independent of
/// a particular histogram implementation. The red HUD patch is display-linear.
fn response(backend: RuntimeConfig) -> PipelineResult<()> {
    check_camera(
        backend,
        sashiko_renderer_pbr::techniques::Technique::ForwardPlus,
    )
}

fn check_camera(
    backend: RuntimeConfig,
    technique: sashiko_renderer_pbr::techniques::Technique,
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
        meshes: 3,
        retired_mesh_versions: 0,
    })?;
    let positions = [[-1., -1., 0.5], [-1., 3., 0.5], [3., -1., 0.5]];
    let vertices =
        positions.map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let mesh = meshes.create(MeshData::surface(&vertices, &[0, 1, 2])?)?;
    let mut mats = Materials::default();
    let mut reference = Renderer::headless(
        backend,
        camera,
        SceneAssets::new(&mut meshes, &mut mats, &[])
            .with_pbr_shaders(output_assets::pbr(backend)?)
            .with_output_programs(output_assets::load(
                backend,
                sashiko_renderer_pbr::passes::output::SdrOutput::capture(false),
            )?),
    )?;
    assert!(reference.set_exposure_compensation(1.).is_err());
    validation::check_validation(reference.into_runtime()?)?;
    let mut objects = Vec::new();
    for y in [0.18, 1.44, 0.01125, 0., 128.] {
        let p = graph::Material::dielectric()
            .base_color([0., 0., 0.])
            .emission_nits([y; 3])
            .with_coverage(graph::Coverage {
                double_sided: true,
                ..Default::default()
            });
        objects.push(RenderObject::new(mesh, mats.create_pbr(p, &[])?));
    }
    // A bright triangle covers roughly two percent of the image at the edge.
    let edge_vertices = [[0.55, 0.55, 0.1], [0.55, 1., 0.1], [1., 0.55, 0.1]]
        .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let edge = meshes.create(MeshData::surface(&edge_vertices, &[0, 1, 2])?)?;
    objects.push(objects[0]);
    objects.push(RenderObject::new(edge, objects[4].material));
    for y in [262144.0, 0.25] {
        let p = graph::Material::dielectric()
            .base_color([0., 0., 0.])
            .emission_nits([y; 3])
            .with_coverage(graph::Coverage {
                double_sided: true,
                ..Default::default()
            });
        objects.push(RenderObject::new(mesh, mats.create_pbr(p, &[])?));
    }
    // The same dark surface, alone, with an isolated glint, and with a
    // broad bright opening. The cut's seed must not change the measured, scene-referred ceiling.
    let opening = [[-0.25, -0.25, 0.1], [-0.25, 1., 0.1], [1., -0.25, 0.1]]
        .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let gap = meshes.create(MeshData::surface(&opening, &[0, 1, 2])?)?;
    let dark = objects.len();
    objects.extend([
        objects[2],
        objects[6],
        objects[2],
        RenderObject::new(gap, objects[1].material),
    ]);
    let mut config = StandardConfig::new(extent);
    config.display = Some(Default::default());
    let format = backend.shader_format();
    use sashiko_renderer_pbr::passes::post::{
        PostProcessProfile, PostProcessPrograms, PostProcessSettings,
    };
    let protected = PostProcessProfile::new(
        PostProcessSettings {
            auto_exposure: true,
            adaptation: [-12., 3., 3., 1.],
            highlight_protection_ev: 2.,
            ..Default::default()
        },
        vec![],
    )?;
    let post = PostProcessPrograms::import(&protected, format, |_| -> PipelineResult<Vec<u8>> {
        panic!("meter-only controls require no additional post passes")
    })?;
    let programs = sashiko_renderer_pbr::techniques::GeometryPrograms::import(
        technique,
        format,
        false,
        |name| {
            Ok(std::fs::read(
                output_assets::root()
                    .join(format.asset_directory())
                    .join(format!("{name}.{}", format.extension())),
            )?)
        },
    )?;
    let mut renderer = Renderer::headless_with_programs(
        backend,
        camera,
        config.clone(),
        programs,
        SceneAssets::new(&mut meshes, &mut mats, &objects)
            .with_pbr_shaders(output_assets::pbr(backend)?)
            .with_output_programs(output_assets::load(
                backend,
                sashiko_renderer_pbr::passes::output::SdrOutput::capture(false),
            )?)
            .with_display_programs(display::neutral(backend)?)
            .with_post_programs(post)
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
    use sashiko_renderer_pbr::passes::output::ExposureMode;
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
    // its unscaled reference.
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
    let daylight = sashiko_renderer_pbr::pbr::Sun::from_lux([0., 0., 1.], [1.; 3], 100_000.)?;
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
    for (range, expected) in [
        (dark..dark + 1, 3.),
        (dark..dark + 2, 3.),
        (dark + 2..dark + 4, 1.),
    ] {
        for seed in [-4., 2.] {
            renderer.cut_camera(camera.camera)?;
            let mut frame = renderer.begin_frame()?;
            frame.set_post_process(protected.camera([0.; 3]).with_exposure_estimate(seed)?)?;
            frame.draw_scene(SceneInput::new(&meshes, &mats, &objects[range.clone()]), 1.)?;
            let ticket = frame.capture_with_exposure()?;
            assert!(renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(20))?);
            let measured = renderer.last_capture_exposure().unwrap();
            assert!(
                (measured.base_ev - expected).abs() < 0.02,
                "{range:?}, {seed}: {measured:?}"
            );
        }
    }
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    mats.clear(&mut rt)?;
    validation::check_validation(rt)
}
// Move two coplanar emissive quads together across a stationary camera.
// The black side can only sample white through the object velocity. A cut
// or an identity change must remove that streak on the very next draw.
fn check_motion(backend: RuntimeConfig, upscale: bool) -> PipelineResult<()> {
    use sashiko_renderer_pbr::{
        passes::{post::*, temporal},
        pbr::Transform,
        techniques::Technique,
    };
    // Both GTAO tap counts and SSR step budgets must also handle the
    // partial 8x8 groups produced by dynamic resolution.
    for (technique, post_quality) in [
        (Technique::ForwardPlus, PostProcessQuality::Balanced),
        (Technique::VisibilityBuffer, PostProcessQuality::Balanced),
        (Technique::ForwardPlus, PostProcessQuality::High),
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
            let params = graph::Material::dielectric()
                .base_color([0., 0., 0.])
                .emission_nits([y; 3])
                .with_coverage(graph::Coverage {
                    double_sided: true,
                    ..Default::default()
                });
            let positions = [[lo, -2., 1.5], [lo, 2., 1.5], [hi, -2., 1.5], [hi, 2., 1.5]];
            let vertices = positions
                .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
            let mesh = meshes.create(MeshData::surface(&vertices, &[0, 1, 2, 2, 1, 3])?)?;
            objects.push(
                RenderObject::new(mesh, mats.create_pbr(params, &[])?).with_motion(
                    sashiko_renderer_pbr::scene::MotionId {
                        instance: id,
                        generation: 0,
                    },
                ),
            );
        }
        if !upscale {
            // The two visible objects end different batches. Fill the first
            // page with one mesh and continue that mesh onto the second page.
            // An incorrect instance ID, page binding or history row leaves a
            // sharp edge where motion blur should have appeared.
            let (dark, bright) = (objects[0], objects[1]);
            objects.clear();
            for id in 2..65 {
                objects.push(dark.with_motion(sashiko_renderer_pbr::scene::MotionId {
                    instance: id,
                    generation: 0,
                }));
            }
            objects.push(dark);
            objects.push(dark.with_motion(sashiko_renderer_pbr::scene::MotionId {
                instance: 65,
                generation: 0,
            }));
            objects.push(bright.with_motion(sashiko_renderer_pbr::scene::MotionId {
                instance: 66,
                generation: 0,
            }));
            objects.push(bright);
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
        let programs = sashiko_renderer_pbr::techniques::GeometryPrograms::import(
            technique, format, false, read,
        )?;
        let motion = read(temporal::MOTION_MODULE)?;
        let cloud = read(temporal::CLOUD_MODULE)?;
        let temporal = if upscale {
            use temporal::TemporalQuality;
            let quality = match technique {
                Technique::ForwardPlus => TemporalQuality::Balanced,
                Technique::VisibilityBuffer => TemporalQuality::High,
            };
            let programs = temporal::TemporalPrograms::import(
                format,
                &motion,
                &cloud,
                &read(temporal::MODULE)?,
            )?
            .with_quality(quality);
            if technique == Technique::ForwardPlus {
                programs.with_supersampled_history(format, &read(temporal::DOWNSAMPLE_MODULE)?)?
            } else {
                programs
            }
        } else {
            temporal::TemporalPrograms::atmosphere_only(format, &motion, &cloud)?
        }
        .with_object_motion(
            format,
            &read("object_motion.vert")?,
            &read("object_motion.frag")?,
            objects.len(),
            &[],
        )?;
        let profile = PostProcessProfile::new(
            PostProcessSettings {
                auto_exposure: false,
                object_blur: 1.,
                shutter_degrees: 360.,
                quality: post_quality,
                ssr: 0.5,
                gtao: 0.5,
                vignette: 0.3,
                ..Default::default()
            },
            vec![],
        )?;
        let post = PostProcessPrograms::import(&profile, format, read)?;
        let choices = [
            sashiko_renderer_pbr::RenderScale::percent(67)?,
            sashiko_renderer_pbr::RenderScale::default(),
        ];
        let mut renderer = Renderer::headless_with_programs(
            backend,
            camera,
            config,
            programs,
            SceneAssets::new(&mut meshes, &mut mats, &objects)
                .with_pbr_shaders(output_assets::pbr(backend)?)
                .with_output_programs(output_assets::load(
                    backend,
                    sashiko_renderer_pbr::passes::output::SdrOutput::capture(false),
                )?)
                .with_display_programs(display::neutral(backend)?)
                .with_render_scale(sashiko_renderer_pbr::RenderScale::percent(if upscale {
                    50
                } else {
                    100
                })?)
                .with_render_scale_options(if upscale { &choices } else { &[] })
                .with_temporal_programs(temporal)
                .with_post_programs(post)
                .with_frame_canvas(frame_canvas::load(backend, false, true)?),
            2.try_into()?,
            |plan| {
                if upscale {
                    use sashiko_renderer_pbr::core::graph::{ImageDesc, SampleCount};
                    plan.reserve_raster_pass("reactivity", SampleCount::X1, |pass| {
                        pass.transient_attachment("mask", ImageDesc::rgba8(32, 32))
                    })?;
                }
                Ok(())
            },
        )?;
        if upscale {
            check_scales(
                &mut renderer,
                camera,
                &mut meshes,
                &mut mats,
                &objects,
                &profile,
            )?;
        } else {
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
                    let dx = if o.motion.unwrap().instance < 2 {
                        dx
                    } else {
                        100.
                    };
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
        }
        let mut rt = renderer.into_runtime()?;
        meshes.release_gpu(&mut rt)?;
        mats.clear(&mut rt)?;
        validation::check_validation(rt)?;
    }
    Ok(())
}

// Switch the raster grid while accepted frames and captures are in
// flight. The stable edge should not acquire a trail, and a HUD patch
// at the lower right must remain a single unfiltered display pixel.
fn check_scales(
    renderer: &mut Renderer,
    camera: CameraView,
    meshes: &mut Meshes,
    mats: &mut Materials,
    objects: &[RenderObject],
    profile: &sashiko_renderer_pbr::passes::post::PostProcessProfile,
) -> PipelineResult<()> {
    use sashiko_renderer_pbr::RenderScale;
    let half = RenderScale::percent(50)?;
    let medium = RenderScale::percent(67)?;
    let full = RenderScale::default();
    assert_eq!(renderer.render_extent(), [32, 32]);
    assert!(
        renderer
            .set_render_scale(RenderScale::percent(55)?)
            .is_err()
    );
    assert_eq!(renderer.render_extent(), [32, 32]);
    let mut display = camera.extent;
    for i in 0..13 {
        if i == 4 {
            renderer.cut_camera(camera.camera)?;
        } else if i == 7 {
            renderer.set_scene_extent(Some([39, 35]), SceneAssets::new(meshes, mats, objects))?;
            assert!(renderer.set_render_scale(medium).is_err());
        } else if i == 8 {
            renderer.set_scene_extent(None, SceneAssets::new(meshes, mats, objects))?;
        } else if i == 10 {
            display = [69, 59];
            renderer.reconfigure(
                CameraView {
                    extent: display,
                    ..camera
                },
                SceneAssets::new(meshes, mats, objects),
            )?;
        }
        let [w, h] = display;
        let mut pending = Vec::new();
        for j in 0..2 {
            let expected = if i == 7 {
                [39, 35]
            } else {
                let choice = [half, medium, full][(2 * i + j) % 3];
                renderer.set_render_scale(choice)?;
                choice.extent(display)
            };
            assert_eq!(renderer.render_extent(), expected);
            if i == 3 && j == 1 {
                let mut cancelled = renderer.begin_frame()?;
                cancelled.draw_scene(SceneInput::new(meshes, mats, objects), 1.)?;
            }
            let mut frame = renderer.begin_frame()?;
            assert_eq!(frame.scene_view().extent, expected);
            assert_eq!(frame.output_extent(), display);
            let mask = if i == 1 && j == 1 {
                use sashiko_renderer_pbr::core::graph::{
                    Attachment, ImageDesc, LoadOp, RasterAttachments, StoreOp,
                };
                let g = frame.graph();
                let mask = g.image("mask", ImageDesc::rgba8(32, 32))?;
                g.attachment_pass(
                    "reactivity",
                    RasterAttachments {
                        colors: &[Attachment {
                            view: g.image_view(mask, 0, 0)?,
                            load: LoadOp::Clear([1., 0., 0., 0.]),
                            store: StoreOp::Store,
                        }],
                        depth: None,
                        color_resolves: &[],
                    },
                )?;
                frame.set_temporal_reactivity(mask)?;
                Some(mask)
            } else {
                None
            };
            frame.set_post_process(profile.camera([0.; 3]))?;
            frame.draw_scene(SceneInput::new(meshes, mats, objects), 1.)?;
            if let Some(mask) = mask {
                assert!(frame.set_temporal_reactivity(mask).is_err());
            }
            frame.draw_overlay(&[Layer {
                rect: RasterRect::new(w - 1, h - 1, 1, 1),
                clip: None,
                paint: Paint::Color([0.25, 0., 0., 1.]),
            }])?;
            let ticket = frame.capture_with_exposure()?;
            assert_eq!(ticket.extent(), display);
            pending.push(ticket);
        }
        let mut rgba = vec![0; (w * h * 4) as usize];
        for ticket in pending {
            assert!(renderer.read_capture(&ticket, &mut rgba, Duration::from_secs(20))?);
            assert_eq!(&rgba[rgba.len() - 4..], &[137, 0, 0, 255]);
            let red = |x: u32| rgba[(4 * ((h / 2) * w + x)) as usize];
            assert!(
                red(w / 2 - 4) < 5 && red(w / 2 + 4) > 150,
                "frame {i} left {} right {}",
                red(w / 2 - 4),
                red(w / 2 + 4)
            );
        }
    }
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_object_motion() -> PipelineResult<()> {
    check_motion(RuntimeConfig::Vulkan(Default::default()), false)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_dynamic_temporal_resolution() -> PipelineResult<()> {
    check_motion(RuntimeConfig::Vulkan(Default::default()), true)
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_object_motion() -> PipelineResult<()> {
    check_motion(RuntimeConfig::D3D12(Default::default()), false)
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_dynamic_temporal_resolution() -> PipelineResult<()> {
    check_motion(RuntimeConfig::D3D12(Default::default()), true)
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
