//! A single oversized leaf exercises real indirect meadow draws, without a
//! landscape, cooked vegetation or a camera-dependent placement recipe.
#[path = "../support/display.rs"]
mod display;
#[path = "../../../sashiko-renderer/examples/support/output_assets.rs"]
mod output_assets;
#[path = "meadow/reflection.rs"]
mod reflection;

use sashiko_renderer_core::{
    graph::{ImageDesc, SampleCount},
    runtime::{ManagedImage, RuntimeConfig},
};
use sashiko_renderer_pbr::{
    PipelineResult, Renderer,
    material::{LeafCluster, MaterialHandle, Materials, UnlitParams, graph},
    meadow::{Crowns, Programs, Workspace},
    mesh::{MeshCapacity, MeshData, Meshes, unlit::Vertex},
    passes::{
        output::{ExposureMode, SdrOutput},
        post::{PostProcessProfile, PostProcessPrograms, PostProcessSettings},
        temporal,
        virtual_shadow::VirtualShadowPrograms,
    },
    pbr::{
        Bounds, LocalLight, PbrVertex, PointLight, Projection, ShadowSettings, Sun, Transform,
        ViewInput,
    },
    pipeline::{AssetPreparation, SceneAssets, SceneInput, StandardConfig},
    scene::{RenderObject, ShadowUpdate},
    techniques::Technique,
    view::{CameraView, ViewId},
};
use std::{
    num::NonZeroUsize,
    time::{Duration, Instant},
};

const SIDE: usize = 96;
const WAIT: Duration = Duration::from_secs(60);
const TABLE: ImageDesc = ImageDesc::rgba32_float(32, 1);
const TEXEL: ImageDesc = ImageDesc::rgba8(1, 1);

fn upload(renderer: &mut Renderer, desc: ImageDesc, bytes: &[u8]) -> PipelineResult<ManagedImage> {
    let (id, image) = renderer.upload_texture("plot", desc, bytes)?;
    let start = Instant::now();
    while !renderer.poll_texture_upload(id)? {
        if start.elapsed() > WAIT {
            return Err("meadow upload timeout".into());
        }
        std::thread::yield_now();
    }
    Ok(image)
}

fn plot(renderer: &mut Renderer) -> PipelineResult<[ManagedImage; 2]> {
    // visibility/meadow.comp: one cell without a terrain height grid. Only
    // its first quarter-metre sample has non-zero fill, at (0, -.75, -1.5).
    let mut field = [[0.; 4]; 32];
    field[1][1] = 2.;
    field[2] = [0.375, -0.75, -1.125, 0.];
    field[3][0] = ((150 << 10) | (255 << 2)) as f32;
    // Stand 0, LOD 0: one subcell points to one range, one strip and
    // a six-row blade. Use four longitudinal spans and a flat normal.
    let mut atlas = [[0.; 4]; 32];
    atlas[0] = [1., 1., 4., 2.];
    atlas[1] = [3., 4., 5., 6.];
    atlas[3][0] = 7.;
    atlas[4] = [20., 1., 0., 0.];
    atlas[20] = [21., 1., 0., 0.];
    atlas[21] = [22., 4., 0.8, 0.];
    atlas[22] = [0., 0., 0., 1.];
    atlas[23][1] = 0.75;
    atlas[24][1] = 1.5;
    atlas[25][0] = 1.;
    atlas[26][3] = 1.;
    let mut table = |rows: [[f32; 4]; 32]| {
        upload(
            renderer,
            TABLE,
            rows.map(|r| r.map(f32::to_le_bytes))
                .as_flattened()
                .as_flattened(),
        )
    };
    Ok([table(field)?, table(atlas)?])
}

fn blocker_pose(shear: f32) -> PipelineResult<Transform> {
    Ok(Transform::new([
        [0.36, shear, 0., -0.62],
        [0., 1., 0., 0.],
        [0., 0., 1., -1.2],
    ])?)
}

fn objects(meshes: &mut Meshes, materials: &mut Materials) -> PipelineResult<[RenderObject; 3]> {
    let square = [[0., -1., 0.], [1., -1., 0.], [1., 1., 0.], [0., 1., 0.]];
    let indices = [0, 1, 2, 2, 3, 0];
    // Keep a regular PBR instance at the left edge of the camera so that
    // the shared prepass has a transform table. It is outside the 2 m
    // shadow range, so cannot itself request pages for the blade.
    let vertices =
        square.map(|p| PbrVertex::new(p, [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let mesh = meshes.create(MeshData::surface(&vertices, &indices)?)?;
    let matte = graph::Material::dielectric().with_coverage(graph::Coverage {
        double_sided: true,
        ..Default::default()
    });
    let mut edge = RenderObject::new(mesh, materials.create_pbr(matte, &[])?);
    edge.transform = Transform::new([[0.25, 0., 0., -1.6], [0., 1., 0., 0.], [0., 0., 1., -1.8]])?;
    edge.casts_shadow = false;
    // Project onto the left side of the blade along the oblique sun ray.
    // A shadow-only caster cannot seed the camera receiver depth itself.
    let mut blocker = RenderObject::new(mesh, edge.material);
    blocker.camera_visible = false;
    blocker.transform = blocker_pose(0.)?;
    // A foreground unlit panel covers the right half of the blade.
    let mesh = meshes.create(MeshData::unlit(
        &square.map(|position| Vertex {
            position,
            color: [1.; 4],
        }),
        &indices,
    )?)?;
    let mut panel = RenderObject::new(
        mesh,
        materials.create_unlit(UnlitParams {
            color: [0., 0., 1., 1.],
        })?,
    );
    panel.transform = Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., -1.25]])?;
    panel.casts_shadow = false;
    Ok([edge, blocker, panel])
}

#[derive(Clone, Copy)]
enum Probe {
    Still,
    Wind,
    #[cfg(feature = "quality-capture")]
    Motion,
    Sun {
        blocked: bool,
    },
    Crown(MaterialHandle),
    Reflection(MaterialHandle, Transform),
    Proxy {
        shear: f32,
        update: ShadowUpdate,
    },
    #[cfg(feature = "window-capture")]
    Depth {
        wind: bool,
    },
}

impl Probe {
    fn lit(self) -> bool {
        matches!(self, Self::Sun { .. } | Self::Proxy { .. })
    }

    fn windy(self) -> bool {
        match self {
            Self::Wind => true,
            #[cfg(feature = "quality-capture")]
            Self::Motion => true,
            #[cfg(feature = "window-capture")]
            Self::Depth { wind } => wind,
            _ => false,
        }
    }
}

#[cfg(feature = "window-capture")]
fn depth_at(image: &[u8], x: usize, y: usize) -> f32 {
    f32::from_le_bytes(image[(y * SIDE + x) * 4..][..4].try_into().unwrap())
}

fn upper_blade_center(image: &[u8]) -> usize {
    let mut sum = 0;
    let mut count = 0;
    for y in 31..48 {
        for x in 26..84 {
            let rgb = &image[(y * SIDE + x) * 4..][..3];
            if rgb[1] > rgb[0] && rgb[1] > rgb[2] {
                sum += x;
                count += 1;
            }
        }
    }
    assert!(count > 40, "missing upper blade");
    sum / count
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Shared,
    Separate,
    Occlusion,
    DifferentFill,
    Msaa,
}

#[cfg(feature = "quality-capture")]
fn assert_wind_velocity(motion: &[u8], panel: bool, point: bool, case: Case) {
    let vx = |x, y| {
        let i = (y * SIDE + x) * 8;
        half::f16::from_le_bytes([motion[i], motion[i + 1]]).to_f32()
    };
    // Motion includes the subpixel jitter of the static camera. At
    // x=82 we see only the panel (or the backdrop), outside the leaf.
    let camera_vx = vx(82, 48);
    let mut peak = 0_f32;
    for y in 30..55 {
        for x in 26..82 {
            let delta = vx(x, y) - camera_vx;
            peak = peak.min(delta);
            if panel && x > 49 {
                assert!(
                    delta.abs() < 0.01,
                    "motion leaked through a foreground panel at {x},{y}: delta={delta}, camera={camera_vx}, {case:?}"
                );
            }
        }
    }
    assert!(
        peak < -0.5,
        "missing wind velocity with panel={panel}, point={point}, {case:?}, vx={peak}, camera={camera_vx}"
    );
}

// Compare the two complementary updates against real full refreshes.
// Use MSAA to observe resolved colour without any blending of previous frames.
fn shadow_recovery(
    mut capture: impl FnMut(Probe) -> PipelineResult<Vec<u8>>,
) -> PipelineResult<()> {
    let mut leaf = |shear, update| capture(Probe::Proxy { shear, update });
    let wind = ShadowUpdate::InterleaveFoliage;
    let contact = ShadowUpdate::Immediate;
    let upright = leaf(0., wind)?;
    let moving = leaf(0.85, wind)?;
    let stopped = leaf(0.85, wind)?;
    let touched = leaf(0., contact)?;
    let bent = leaf(0.85, contact)?;
    assert!(
        upright != bent,
        "the wind probe did not move the projected shadow"
    );
    assert!(
        touched == upright,
        "contact left a stale shadow for one frame"
    );
    assert!(
        stopped == bent,
        "a shadow survived the second tile phase after the wind stopped"
    );
    // Exercise the other phase too, without a camera cut or a material change.
    leaf(0., wind)?;
    let other = leaf(0.85, wind)?;
    assert!(
        moving != bent || other != bent,
        "the test never exercised staggered tile updates"
    );
    assert!(
        leaf(0.85, wind)? == bent,
        "the alternate phase left stale tiles"
    );
    Ok(())
}

fn check(backend: RuntimeConfig) -> PipelineResult<()> {
    for case in [
        Case::Shared,
        Case::Separate,
        Case::Occlusion,
        Case::DifferentFill,
        Case::Msaa,
    ] {
        run(backend, case).map_err(|e| format!("{case:?}: {e}"))?;
    }
    Ok(())
}

fn run(backend: RuntimeConfig, case: Case) -> PipelineResult<()> {
    let motion_enabled = case != Case::Msaa;
    let format = backend.shader_format();
    let root = output_assets::root().join(format.asset_directory());
    let read = |name: &str| -> PipelineResult<Vec<u8>> {
        Ok(std::fs::read(
            root.join(format!("{name}.{}", format.extension())),
        )?)
    };
    let camera = CameraView {
        id: ViewId(0),
        extent: [SIDE as u32; 2],
        camera: ViewInput::new(
            [
                [1., 0., 0., 0.],
                [0., -1., 0., 0.],
                [0., 0., -2., -1.],
                [0., 0., -2., 0.],
            ],
            [0.; 3],
            [0., 0., -1.],
            [1., 2.],
            Projection::Perspective,
        )?,
    };
    let mut config = StandardConfig::new(camera.extent);
    config.technique = Technique::ForwardPlus;
    config.depth_prepass = case != Case::Separate;
    config.two_pass_occlusion = case == Case::Occlusion;
    if case == Case::Msaa {
        config.samples = SampleCount::X4;
    }
    config.display = Some(Default::default());
    config.shadows = sashiko_renderer_pbr::pbr::DirectionalShadows::virtual_map(
        ShadowSettings {
            resolution: 64,
            // Exercise levels 6 and 7 where a wind-only change can be staggered.
            virtual_lod_bias: if case == Case::Msaa { 6 } else { 0 },
            distance: 2.,
            ..Default::default()
        },
        VirtualShadowPrograms::import(format, false, None, read)?,
    );
    let temporal = temporal::TemporalPrograms::import(
        format,
        &read(temporal::MOTION_MODULE)?,
        &read(temporal::CLOUD_MODULE)?,
        &read(temporal::MODULE)?,
    )?
    .with_object_motion(
        format,
        &read("object_motion.vert")?,
        &read("object_motion.frag")?,
        3,
        &[],
    )?;
    // Prepare all three G-buffer outputs for the split path. Do not add
    // reflections or automatic exposure to the measured colour.
    let profile = PostProcessProfile::new(
        PostProcessSettings {
            auto_exposure: false,
            ssr: 1.,
            ..Default::default()
        },
        vec![],
    )?;
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let mut materials = Materials::default();
    let objects = objects(&mut meshes, &mut materials)?;
    let light = [LocalLight::Point(PointLight::from_candela(
        [0., 0., -0.5],
        4.,
        [1.; 3],
        0.9,
    )?)];
    let mut assets = SceneAssets::new(&mut meshes, &mut materials, &objects)
        .with_lights(&light)
        .with_output_programs(output_assets::load(backend, SdrOutput::capture(false))?)
        .with_display_programs(display::neutral(backend)?)
        .with_pbr_shaders(super::procedural::load(format, output_assets::root())?)
        .with_meadow_programs(Programs::import(format, read)?);
    // Multisampled colour resolves without a readable depth or TAA output.
    if motion_enabled {
        assets = assets
            .with_temporal_programs(temporal)
            .with_post_programs(PostProcessPrograms::import(&profile, format, read)?);
    }
    // Each of the three grass banks can submit 128 indirect camera draws.
    assets.reserve_pbr_instances_by_pass(384, 384, 0);
    let mut renderer =
        Renderer::headless_configured(backend, camera, config, assets, NonZeroUsize::MIN, |_| {
            Ok(())
        })?;
    renderer.set_exposure_mode(ExposureMode::Fixed(0.))?;
    renderer.prepare_texture("plot", TABLE, 2)?;
    let reflections = matches!(case, Case::Shared | Case::Separate);
    renderer.prepare_texture("plot", TEXEL, if reflections { 5 } else { 3 })?;
    let tables = plot(&mut renderer)?;
    let color = upload(&mut renderer, TEXEL, &[20, 180, 24, 255])?;
    let detail = upload(&mut renderer, TEXEL, &[128, 128, 255, 160])?;
    let orm = upload(&mut renderer, TEXEL, &[255, 195, 0, 255])?;
    let mut blade = |fill| -> PipelineResult<_> {
        let mut leaf = LeafCluster::new(
            color.snapshot().clone().into(),
            detail.snapshot().clone().into(),
            0.5,
        );
        leaf.fill_nits = fill;
        Ok(materials.insert_pbr(leaf.blade(orm.snapshot().clone().into(), 0., 0)?))
    };
    let mut blades = [blade([0.08; 3])?; 16];
    if case == Case::DifferentFill {
        // A different unused bank forbids reusing its neighbour's fill.
        blades[1] = blade([1., 0., 0.])?;
    }
    // Reuse the edge quad to compare a crown matching the blade fill with
    // one that needs a separate lighting pass. Keep the grass bank fixed.
    let crowns = if case == Case::Shared {
        let mut spray = |fill| -> PipelineResult<_> {
            let mut leaf = LeafCluster::new(
                color.snapshot().clone().into(),
                detail.snapshot().clone().into(),
                0.5,
            );
            leaf.fill_nits = fill;
            Ok(materials.insert_pbr(leaf.sprays(0.)?))
        };
        Some([spray([0.08; 3])?, spray([20., 0., 0.])?])
    } else {
        None
    };
    let swatches = reflections
        .then(|| reflection::Swatches::new(&mut renderer, &mut materials, &color, &detail))
        .transpose()?;
    let mut scene = SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&light);
    if let Some(samples) = &swatches {
        for material in samples.cards {
            scene.preload_pair(objects[0].mesh, material);
        }
    }
    for crown in crowns.into_iter().flatten() {
        scene.preload_pair(objects[0].mesh, crown);
    }
    if case == Case::Msaa {
        scene.preload_pair(objects[1].mesh, blades[0]);
    } else {
        scene.preload_material(blades[0]);
    }
    if case == Case::DifferentFill {
        scene.preload_material(blades[1]);
    }
    renderer.prepare_scene(scene)?;
    let mut segments = [[1; 10]; 3];
    segments[0][0] = 4;
    let mut workspace = Workspace::new(segments)?;
    let contacts = vec![0; 80 + 8 * (128 * 128 + 64 * 64)];
    let mut view = [[0.; 4]; 13];
    view[0][3] = 1.;
    view[1] = [1., 0., 0., 1.];
    view[2] = [0., 1., 0., 1.];
    view[3][2] = -1.;
    view[4] = [-0.125, -1.625, 1., 1.];
    // Zero controls force LOD 0. Cut history between lighting conditions
    // and retain it when applying a subsequent breeze.
    let bounds = Bounds::new([-2.; 3], [2.; 3])?;
    let sun = Sun::from_lux([-1., 0., 1.], [1.; 3], 5.)?;
    let mut green = [0; 4];
    for (index, (panel, point)) in [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .enumerate()
    {
        let mut last = None;
        let settings = (panel, point);
        let mut capture = |probe: Probe, (panel, point): (bool, bool)| -> PipelineResult<Vec<u8>> {
            let mut scene = objects;
            // Blades must be drawable without any ordinary instance table.
            if let Probe::Crown(material) = probe {
                scene[0].material = material;
            } else if let Probe::Reflection(material, pose) = probe {
                scene[0].material = material;
                scene[0].transform = pose;
            } else {
                scene[0].camera_visible = panel || point;
            }
            if let Probe::Proxy { shear, update } = probe {
                scene[1].material = blades[0];
                scene[1].surface.shadow_update = update;
                scene[1].transform = blocker_pose(shear)?;
            } else {
                scene[1].casts_shadow = matches!(probe, Probe::Sun { blocked: true });
            }
            if matches!(
                probe,
                Probe::Still | Probe::Sun { .. } | Probe::Crown(_) | Probe::Reflection(..)
            ) {
                renderer.cut_camera(camera.camera)?;
                last = None;
            }
            view[6][0] = if probe.windy() { 16. } else { 0. };
            #[cfg(feature = "frame-profiling")]
            let trace = sashiko_renderer_core::profiling::trace::Session::start(1, Instant::now())?;
            let mut frame = renderer.begin_frame()?;
            if motion_enabled {
                assert_eq!(frame.previous_scene_graph(), last);
                last = Some(frame.graph().graph_id());
                frame.set_post_process(profile.camera([0.; 3]))?;
            }
            let draw = workspace.record(
                &mut frame,
                tables.each_ref().map(|t| t.snapshot()),
                view,
                &contacts,
                blades,
                Crowns::default(),
            )?;
            let mut input = SceneInput::new(&meshes, &materials, &scene[..2 + usize::from(panel)])
                .with_bounds(bounds)
                .with_sun(if probe.lit() { sun } else { Sun::OFF })
                .with_lights(if point { &light } else { &[] })
                .with_meadow(draw);
            if matches!(probe, Probe::Reflection(..)) {
                input.environment = Some(&swatches.as_ref().unwrap().environment);
            }
            frame.draw_scene(input, 1.)?;
            #[cfg(feature = "frame-profiling")]
            {
                let recorded = trace.finish();
                let path = if point {
                    "foliage.path.forward_local"
                } else if case == Case::DifferentFill {
                    "foliage.path.forward_fill"
                } else if case != Case::Shared {
                    "foliage.path.forward_other"
                } else if panel {
                    "foliage.path.split_late"
                } else {
                    "foliage.path.early"
                };
                assert!(
                    recorded.frames[0].counters.contains(&(path, 1)),
                    "expected foliage path {path}: {:?}",
                    recorded.frames[0].counters
                );
            }
            let ticket = match probe {
                #[cfg(feature = "window-capture")]
                Probe::Depth { .. } => frame.capture_depth()?,
                #[cfg(feature = "quality-capture")]
                Probe::Motion => frame.capture_motion()?,
                _ => frame.capture()?,
            };
            let bytes = match probe {
                #[cfg(feature = "quality-capture")]
                Probe::Motion => 8,
                _ => 4,
            };
            let mut out = vec![0; SIDE * SIDE * bytes];
            assert!(renderer.read_capture(&ticket, &mut out, WAIT)?);
            Ok(out)
        };
        let still = capture(Probe::Still, settings)?;
        let pixel = |x: usize| &still[(48 * SIDE + x) * 4..][..3];
        green[index] = pixel(43)[1];
        let right = pixel(53);
        assert!(
            pixel(43)[1] > pixel(43)[0],
            "missing grass in case {index}: {:?}",
            pixel(43)
        );
        assert_eq!(
            right[2] > right[1],
            panel,
            "occlusion in case {index}: {right:?}"
        );
        #[cfg(feature = "window-capture")]
        if motion_enabled {
            let depth = capture(Probe::Depth { wind: false }, settings)?;
            let z = |x: usize| depth_at(&depth, x, 48);
            assert!((z(43) - 2. / 3.).abs() < 0.001, "grass depth {}", z(43));
            let expected = if panel { 0.4 } else { 2. / 3. };
            assert!(
                (z(53) - expected).abs() < 0.001,
                "panel/grass depth {}",
                z(53)
            );
        }
        #[cfg(feature = "quality-capture")]
        if motion_enabled {
            // Change just one setting between still and bent frames,
            // with no camera cut. Both the forward and split paths must
            // see the previous blade, even when the previous path differs.
            for source in [settings, (panel, !point), (!panel, point)] {
                if source != settings {
                    capture(Probe::Depth { wind: false }, source)?;
                }
                let motion = capture(Probe::Motion, settings)?;
                assert_wind_velocity(&motion, panel, point, case);
            }
            // Reset wind and history before checking the same transition in colour.
            capture(Probe::Still, settings)?;
        }
        if !panel {
            let bent = capture(Probe::Wind, settings)?;
            assert!(
                upper_blade_center(&bent) > upper_blade_center(&still) + 3,
                "missing wind response in case {index}"
            );
            #[cfg(feature = "window-capture")]
            if motion_enabled {
                let depth = capture(Probe::Depth { wind: true }, settings)?;
                assert_eq!(
                    depth_at(&depth, 48, 32),
                    1.,
                    "stale wind depth in case {index}"
                );
            }
        }
        let sample = (48 * SIDE + 43) * 4 + 1;
        let direct = capture(Probe::Sun { blocked: false }, settings)?[sample];
        let shadow = capture(Probe::Sun { blocked: true }, settings)?[sample];
        assert!(
            direct > shadow.saturating_add(12),
            "missing VSM receiver in case {index}: direct={direct} shadow={shadow}"
        );
        if let Some([common, red]) = crowns
            && index == 0
        {
            let a = capture(Probe::Crown(common), settings)?;
            let b = capture(Probe::Crown(red), settings)?;
            let crown = (48 * SIDE + 8) * 4;
            assert!(
                b[crown] > a[crown].saturating_add(12),
                "crown inherited the grass fill"
            );
            assert!(
                a[sample].abs_diff(b[sample]) <= 3,
                "grass inherited the crown fill"
            );
        }
        if let Some(samples) = &swatches
            && index == 0
        {
            samples.check(|probe| capture(probe, settings))?;
        }
        if case == Case::Msaa && index == 0 {
            shadow_recovery(|probe| capture(probe, settings))?;
        }
    }
    assert!(
        green[0].abs_diff(green[1]) <= 3,
        "unlit changed uncovered grass: {green:?}"
    );
    assert!(
        green[2] > green[0].saturating_add(12) && green[3] > green[1].saturating_add(12),
        "no local light contribution: {green:?}"
    );
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    drop((tables, color, detail, orm, swatches));
    super::runtime::check_validation(runtime)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU"]
fn vulkan_meadow_receivers() -> PipelineResult<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU"]
fn d3d12_meadow_receivers() -> PipelineResult<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
