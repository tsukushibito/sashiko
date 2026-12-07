#![cfg(feature = "vulkan")]
use sashiko_renderer::{
    core::{
        capacity::{GraphRequirements, WorkingSet},
        graph::{BufferDesc, ImageDesc},
        runtime::{Runtime, RuntimeConfig, VulkanConfig},
        vulkan::ValidationMode,
    },
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiPanel, DdgiPlacement, DdgiTracking, DdgiVolume,
        FRAME_BYTES, PreparedDdgi,
    },
    material::{Materials, PbrParams},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::pbr::PbrShaderAssets,
    pbr::{DdgiView, LocalLight, PbrVertex, RectLight},
    pipeline::*,
    unlit_forward::IDENTITY,
};
use std::{path::Path, time::Duration};
const VIEW: [u32; 2] = [24, 16];

#[test]
#[ignore = "requires Vulkan Ray Query with Core and SyncVal"]
fn standard_camera_samples_gpu_ddgi() -> PipelineResult<()> {
    for technique in [
        Technique::Forward,
        Technique::ForwardPlus,
        Technique::Deferred,
    ] {
        compare(technique, false, false)?;
        compare(technique, true, false)?;
    }
    // A black dielectric hit can return light only through its gloss; a
    // fully metallic receiver can see it only through scene reflection.
    compare(Technique::Forward, true, true)
}

fn compare(technique: Technique, tracked: bool, glossy: bool) -> PipelineResult<()> {
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let vertices: Vec<_> = uv
        .iter()
        .map(|&[u, v]| {
            PbrVertex::new(
                [2. * u - 1., 2. * v - 1., 0.5],
                [0., 0., -1.],
                [1., 0., 0., 1.],
                [u, v],
            )
        })
        .collect::<Result<_, _>>()?;
    let mesh = meshes.create(MeshData::pbr(&vertices, &[0, 2, 1, 0, 3, 2])?)?;
    let mut materials = Materials::default();
    let mut white = PbrParams::color([1.; 4]);
    white.factors.double_sided = true;
    if glossy {
        white.factors.metallic = 1.;
        white.factors.roughness = 0.8;
    }
    let material = materials.create_pbr(white)?;
    let objects = [RenderObject::new(mesh, material)];
    let camera = CameraView {
        id: ViewId(0),
        extent: VIEW,
        camera: ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            Projection::Orthographic,
        )?,
    };
    let mut config = RuntimeConfig::Vulkan(VulkanConfig {
        validation: ValidationMode::Required,
        ..Default::default()
    });
    let format = config.shader_format();
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sashiko-renderer/standard-shaders");
    let programs = GeometryPrograms::import(technique, format, true, |module| {
        Ok(std::fs::read(
            directory
                .join(format.asset_directory())
                .join(format!("{module}.{}", format.extension())),
        )?)
    })?;
    let shaders = PbrShaderAssets::from_directory(format, directory);
    let group = CameraGroup::standard(
        camera,
        programs,
        StandardConfig::new(VIEW).with_shader_assets(shaders),
    );
    let light = RectLight::from_lumens(
        [0., 0., 0.],
        [0.3, 0., 0.],
        [0., 0.3, 0.],
        [0.2, 0.7, 1.],
        20.,
        20.,
    )?;
    let panels = [DdgiPanel::from_rect(light)?];
    let lights = [LocalLight::Rect(light), LocalLight::Rect(light.reversed())];
    let mut setup = RendererSetup::new(group);
    setup.frames_in_flight = 4.try_into()?;
    let mut plan = setup
        .prepare(SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&lights))?;

    let grid = DdgiVolume::new([-1., -1., -0.75], [1., 1., 0.5], [4; 3])?;
    let grid = if tracked {
        DdgiVolume::new([-0.6, -1., -0.75], [0.6, 1., 1.75], [4; 3])?
    } else {
        grid
    };
    let tracking = DdgiTracking::new(grid, 48, Some((2, 20)), true)?;
    let [w, h] = if tracked {
        tracking.image_extent()
    } else {
        grid.image_extent()
    };
    let image = ImageDesc::rgba16_float(w, h);
    let hdr = ImageDesc::rgba16_float(VIEW[0], VIEW[1]);
    plan.reserve_readback("linear HDR", hdr)?;
    let sizes = if tracked {
        [
            128,
            tracking.frame_bytes(),
            tracking.ray_bytes(),
            tracking.atlas_bytes(),
        ]
    } else {
        [128, FRAME_BYTES, grid.ray_bytes(), grid.atlas_bytes()]
    };
    // A white wall in front of the camera receiver reflects the panel onto it.
    let [a, b, c, d] = [
        [-2., -2., -0.75],
        [2., -2., -0.75],
        [2., 2., -0.75],
        [-2., 2., -0.75],
    ];
    // Classification needs the camera receiver to be represented in the TLAS.
    let [e, f, g, h] = [a, b, c, d].map(|[x, y, _]| [x, y, 0.5]);
    let triangles = [[a, b, c], [a, c, d], [e, g, f], [e, h, g]];
    let placement = if tracked {
        DdgiPlacement::tracked(tracking, &triangles)?
    } else {
        DdgiPlacement::fixed(grid, &triangles)?
    };
    let placement_desc = BufferDesc {
        size: placement.initial_data().len() as u64,
    };
    let prep = plan.preparation_mut();
    prep.reserve_buffer(placement_desc, 1)?;
    for size in sizes {
        prep.reserve_buffer(BufferDesc { size }, 1)?;
    }
    prep.reserve_transient_image("DDGI camera image", image)?;
    prep.add_graph_requirements(GraphRequirements {
        resources: 5,
        passes: 5,
        accesses: 5,
        upload_bytes: (128 + sizes[1] + 2 * sizes[3] + placement_desc.size) as usize,
        name_bytes: 160,
        ..Default::default()
    })?;
    plan.fit_backend(&mut config)?;
    #[allow(unreachable_patterns)]
    let mut settings = match config {
        RuntimeConfig::Vulkan(settings) => settings,
        _ => unreachable!(),
    };
    // Program layouts are available after constructing the TLAS on this device.
    settings.max_shader_bindings += 4;
    let limits = plan.runtime_limits(Default::default())?;
    let mut runtime = Runtime::try_new_vulkan_ray_query(settings, limits, WorkingSet::default())?
        .ok_or("no Vulkan Ray Query")?;
    let vk = runtime.as_vulkan().unwrap();
    let monitor = vk.validation_monitor();
    let (scene, _) = sashiko_lighting_bake::build_opaque_ray_query_scene(vk, &triangles)?;
    let mut ddgi = PreparedDdgi::new(scene, &placement, 1)?;
    for (name, program) in ddgi.update_programs().chain(std::iter::once((
        "publish DDGI irradiance",
        &ddgi.programs()[3],
    ))) {
        plan.preparation_mut().reserve_dispatch(name, program)?;
    }
    plan.prepare_runtime(&mut runtime)?;
    let mut renderer = plan.begin_with_runtime(runtime)?.wait()?;
    let wall: [f32; 8] = if glossy {
        [0., 0., 1., 1.8, 0., 0., 0., 0.]
    } else {
        [0., 0., 1., 0., 0.8, 0.8, 0.8, 0.]
    };
    let mut world = wall.repeat(2);
    world.extend([0., 0., -1., 0., 0., 0., 0., 0.].repeat(2));
    let materials_bytes: Vec<_> = world.into_iter().flat_map(f32::to_le_bytes).collect();
    let mut centers = Vec::new();
    let history = renderer
        .runtime()
        .register_buffer("camera probe history", BufferDesc { size: sizes[3] })?;
    let placement_key = renderer
        .runtime()
        .register_buffer("placement", placement_desc)?;
    let snapshot = renderer
        .runtime()
        .register_buffer("camera grid", BufferDesc { size: sizes[1] })?;
    const WARMUP: u32 = 384;
    let modes = [
        DdgiView::Direct,
        DdgiView::Indirect,
        DdgiView::Shaded,
        DdgiView::Indirect,
        DdgiView::Indirect,
    ];
    for tick in 0..WARMUP + if tracked { 5 } else { 3 } {
        let index = tick.saturating_sub(WARMUP) as usize;
        let mode = modes[index];
        let camera_x = if index == 4 { 0.23 } else { 0. };
        let grid_x = if index == 4 { 0.38 } else { 0. };
        let mut matrix = IDENTITY;
        matrix[3][0] = -camera_x;
        let camera = CameraView {
            camera: ViewInput::new(
                matrix,
                [camera_x, 0., -1.],
                [0., 0., 1.],
                [1., 2.],
                Projection::Orthographic,
            )?,
            ..camera
        };
        let saved_grid = renderer.runtime().refresh_buffer(snapshot)?;
        let placement_state = renderer.runtime().refresh_buffer(placement_key)?;
        let retained = renderer.runtime().refresh_buffer(history)?;
        let mut frame = renderer.begin_frame()?;
        let g = frame.graph();
        let mut buffer = |i: usize| g.buffer("DDGI buffer", BufferDesc { size: sizes[i] });
        let b = DdgiBuffers {
            world: buffer(0)?,
            rays: buffer(2)?,
            frame: g.import_buffer("camera grid", &saved_grid)?,
            placement: g.import_buffer("placement", &placement_state)?,
            atlas: g.import_buffer("camera probe history", &retained)?,
        };
        g.upload_buffer("wall material", b.world, 0, &materials_bytes)?;
        if tick == 0 {
            g.upload_buffer("placement", b.placement, 0, placement.initial_data())?;
            g.upload_buffer("reset history", b.atlas, 0, &vec![0; sizes[3] as usize])?;
        }
        if !matches!(index, 1 | 2) {
            let lighting = if glossy {
                // Isolate GI-only shading for the glossy material test.
                DdgiLighting::from_panels(tick, 0, [0.; 3], &panels)
            } else {
                DdgiLighting::from_scene(
                    tick,
                    0,
                    [0.; 3],
                    SceneInput::new(&meshes, &materials, &objects).with_lights(&lights),
                )
            };
            if tracked {
                let anchor = DdgiCamera {
                    previous: [0., 0., 0.5],
                    current: [camera_x, 0., 0.5],
                };
                ddgi.update_camera(g, b, anchor, lighting)?;
            } else {
                ddgi.update(g, b, lighting)?;
            }
        }
        g.export_buffer(b.frame)?;
        if index >= 3 {
            // Known RGB fields isolate actual raster cascade interpolation from ray noise.
            let mut atlas = Vec::new();
            for light in [1f32, 0.25] {
                for _ in 0..grid.probe_count() {
                    let encoded = (0.5 * light).powf(0.2);
                    for index in 0..321 {
                        let texel = if index < 64 {
                            [encoded, encoded, encoded, 1.]
                        } else if index < 320 {
                            [2., 8., 0., 1.]
                        } else {
                            // On the scrolled frame deactivate the entire near level.
                            let active = !(camera_x != 0. && light == 1.);
                            [0., 0., 0., if active { 1. } else { -1. }]
                        };
                        atlas.extend(texel.into_iter().flat_map(f32::to_le_bytes));
                    }
                }
            }
            g.upload_buffer("cascade reference", b.atlas, 0, &atlas)?;
        }
        g.export_buffer(b.atlas)?;
        let image = g.image("DDGI camera image", image)?;
        let published = ddgi.publish(g, b, image)?;
        let input = SceneInput::new(&meshes, &materials, &objects)
            .with_ddgi(published, mode)
            .with_lights(if glossy { &[] } else { &lights });
        let bound = frame.bind_for_view(camera.id, input)?;
        let color = frame.draw_view(bound, &camera)?.color;
        let token = frame.graph().readback_image("linear HDR", color)?;
        let ticket = frame.submit()?;
        let mut done = renderer
            .runtime()
            .wait_for_frame(ticket.id(), Duration::from_secs(30))?
            .ok_or("camera timeout")?;
        if tick < WARMUP {
            continue;
        }
        let mut bytes = vec![0; hdr.byte_len().unwrap() as usize];
        done.readback_into(token, &mut bytes)?;
        let at = ((VIEW[1] / 2 * VIEW[0] + VIEW[0] / 2) * 8) as usize;
        if index >= 3 {
            let channel = |x: usize| {
                let i = ((VIEW[1] / 2 * VIEW[0]) as usize + x) * 8;
                half::f16::from_le_bytes(bytes[i..i + 2].try_into().unwrap()).to_f32()
            };
            let interior = channel(14);
            assert!(interior > 0.01);
            for x in 0..VIEW[0] as usize {
                let pos = 2. * (x as f32 + 0.5) / VIEW[0] as f32 - 1. + camera_x;
                if pos > 1. {
                    continue;
                }
                let weight = ((0.6 - (pos - grid_x).abs()) / 0.38).clamp(0., 1.);
                let expected = if index == 4 {
                    1.0
                } else {
                    0.25 + 0.75 * weight
                };
                assert!(
                    (channel(x) / interior - expected).abs() < 0.003,
                    "{technique:?} x={x} seam {}, expected {expected}",
                    channel(x) / interior
                );
            }
        }
        centers.push(std::array::from_fn::<_, 3, _>(|i| {
            half::f16::from_le_bytes(bytes[at + 2 * i..at + 2 * i + 2].try_into().unwrap()).to_f32()
        }));
    }
    eprintln!("{technique:?} direct, indirect, shaded {centers:?}");
    for ((d, b), s) in centers[0].into_iter().zip(centers[1]).zip(centers[2]) {
        if glossy {
            assert!(d == 0. && b > 1e-6 && (s - b).abs() <= 0.002 * b);
        } else {
            assert!(d > 0.001 && b > 0.001 && (s - d - b).abs() < 0.003 * (1. + s));
        }
    }
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    drop(runtime);
    let report = monitor.report();
    assert!(
        report.is_clean()
            && report.core_validation == Some(true)
            && report.synchronization_validation == Some(true),
        "{report:?}"
    );
    Ok(())
}
