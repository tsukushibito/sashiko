//! Separately time a complete offscreen Forward frame without the sample observer.
use super::*;
use glam::{Mat4, Vec3};
use sashiko_renderer::{
    core::{
        capacity::{GraphRequirements, WorkingSet},
        graph::ImageDesc,
        runtime::{Runtime, RuntimeConfig, VulkanConfig},
    },
    material::{Materials, PbrParams},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::pbr::PbrShaderAssets,
    pbr::{DdgiView, LocalLight, PbrVertex, RectLight},
    pipeline::*,
};
const VIEW: [u32; 2] = [576, 444];
pub(super) fn camera(pos: [f32; 3], index: usize) -> Result<CameraView> {
    let t = ((index as f32 - 119.) / 60.).clamp(0., 1.);
    let target = Vec3::new(1.6, 3.15, 1.4).lerp(Vec3::new(5.138153, 3.570651, -0.5171925), t);
    let eye = Vec3::from(pos);
    let direction = (target - eye).normalize();
    let aspect = VIEW[0] as f32 / VIEW[1] as f32;
    let fov = 60.060864f32;
    let mut proj = Mat4::perspective_rh(fov.to_radians(), aspect, 0.02, 500.);
    proj.y_axis.y *= -1.;
    let matrix = proj * Mat4::look_to_rh(eye, direction, Vec3::Y);
    Ok(CameraView {
        id: ViewId(0),
        extent: VIEW,
        camera: ViewInput::new(
            matrix.to_cols_array_2d(),
            eye.to_array(),
            direction.as_dvec3().to_array(),
            [0.02, 500.],
            Projection::SymmetricPerspective {
                vertical_fov_degrees: fov,
                aspect,
            },
        )?,
    })
}
pub(super) fn measure(
    out: &Path,
    triangles: &[[[f32; 3]; 3]],
    world: &[u8],
    timeline: &[[f32; 4]],
    tracking: DdgiTracking,
    validation: ValidationMode,
    metal: bool,
) -> Result<()> {
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let mut vertices = Vec::with_capacity(3 * triangles.len());
    for (tri, record) in triangles.iter().zip(world.as_chunks::<32>().0.iter()) {
        let n = Vec3::from_array(std::array::from_fn(|j| {
            f32::from_le_bytes(record[j * 4..j * 4 + 4].try_into().unwrap())
        }));
        let tangent = n.any_orthonormal_vector().extend(1.).to_array();
        for &p in tri {
            vertices.push(PbrVertex::new(p, n.to_array(), tangent, [0., 0.])?);
        }
    }
    let indices = (0..u32::try_from(vertices.len())?).collect::<Vec<_>>();
    let mesh = meshes.create(MeshData::pbr(&vertices, &indices)?)?;
    let mut materials = Materials::default();
    // Override only the visible receiver. Keep probe hits identical for A/B runs.
    let mut params = PbrParams::color([0.6, 0.6, 0.6, 1.]);
    if metal {
        params.factors.metallic = 1.;
        params.factors.roughness = 0.45;
        params.factors.base_color = [0.8, 0.8, 0.8, 1.];
    }
    let material = materials.create_pbr(params)?;
    let objects = [RenderObject::new(mesh, material)];
    let mut cfg = RuntimeConfig::Vulkan(VulkanConfig {
        validation,
        ..Default::default()
    });
    let format = cfg.shader_format();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sashiko-renderer/standard-shaders");
    let prog = GeometryPrograms::import(Technique::Forward, format, true, |m| {
        Ok(fs::read(
            dir.join(format.asset_directory())
                .join(format!("{m}.{}", format.extension())),
        )?)
    })?;
    let group = CameraGroup::standard(
        camera(timeline[0][..3].try_into()?, 0)?,
        prog,
        StandardConfig::new(VIEW).with_shader_assets(PbrShaderAssets::from_directory(format, dir)),
    );
    let make_light = |x| {
        RectLight::from_lumens(
            [x, 10.431109, -0.559192],
            [2.5, 0., 0.],
            [0., 0., 0.5],
            [16.; 3],
            16. * 5. * std::f32::consts::PI,
            100.,
        )
    };
    let rects = [make_light(-4.739024)?, make_light(2.899622)?];
    let lights = rects
        .into_iter()
        .flat_map(|r| [LocalLight::Rect(r), LocalLight::Rect(r.reversed())])
        .collect::<Vec<_>>();
    let mut setup = RendererSetup::new(group);
    setup.frames_in_flight = 4.try_into()?;
    let mut plan = setup
        .prepare(SceneAssets::new(&mut meshes, &mut materials, &objects).with_lights(&lights))?;
    let placement = DdgiPlacement::tracked(tracking, triangles)?;
    let mut sizes = vec![
        world.len() as u64,
        tracking.frame_bytes(),
        tracking.ray_bytes(),
        tracking.atlas_bytes(),
        placement.initial_data().len() as u64,
    ];
    if tracking.convergence_bytes() > 0 {
        sizes.push(tracking.convergence_bytes());
    }
    let [w, h] = tracking.image_extent();
    let image = ImageDesc::rgba16_float(w, h);
    let hdr = ImageDesc::rgba16_float(VIEW[0], VIEW[1]);
    plan.reserve_readback("check raster camera", hdr)?;
    let prep = plan.preparation_mut();
    for &size in &sizes {
        prep.reserve_buffer(BufferDesc { size }, 1)?;
    }
    prep.reserve_transient_image("publish GI", image)?;
    prep.add_graph_requirements(GraphRequirements {
        resources: 5 + usize::from(tracking.convergence_bytes() > 0),
        passes: 8 + 2 * usize::from(tracking.convergence_bytes() > 0),
        accesses: 10 + 2 * usize::from(tracking.convergence_bytes() > 0),
        upload_bytes: (sizes[0] + sizes[1] + sizes[3] + sizes[4] + tracking.convergence_bytes())
            as usize,
        name_bytes: 256,
        ..Default::default()
    })?;
    plan.fit_backend(&mut cfg)?;
    #[allow(unreachable_patterns)]
    let mut settings = match cfg {
        RuntimeConfig::Vulkan(v) => v,
        _ => unreachable!(),
    };
    settings.max_shader_bindings += if tracking.convergence_bytes() > 0 {
        5
    } else {
        4
    };
    settings.staging_bytes = settings
        .staging_bytes
        .max(sizes.iter().sum::<u64>() + hdr.byte_len().unwrap());
    let mut rt = Runtime::try_new_vulkan_ray_query(
        settings,
        plan.runtime_limits(Default::default())?,
        WorkingSet::default(),
    )?
    .ok_or("no ray query")?;
    let vk = rt.as_vulkan().unwrap();
    let monitor = vk.validation_monitor();
    let (scene, _) = sashiko_lighting_bake::build_opaque_ray_query_scene(vk, triangles)?;
    let mut ddgi = PreparedDdgi::new(scene, &placement, 1)?;
    for (name, program) in ddgi.update_programs().chain(std::iter::once((
        "publish DDGI irradiance",
        &ddgi.programs()[3],
    ))) {
        plan.preparation_mut().reserve_dispatch(name, program)?;
    }
    plan.prepare_runtime(&mut rt)?;
    let mut renderer = plan.begin_with_runtime(rt)?.wait()?;
    let keys = sizes
        .iter()
        .map(|&size| {
            renderer
                .runtime()
                .register_buffer("GI history", BufferDesc { size })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    renderer.runtime().set_profiling(true)?;
    let zero = vec![0u8; sizes[3] as usize];
    let mut log = fs::File::create(out.join("raster.csv"))?;
    writeln!(log, "frame,offscreen_gpu_ms")?;
    for (index, snapshot) in timeline.iter().enumerate().take(300) {
        let pos = snapshot[..3].try_into()?;
        let view = camera(pos, index)?;
        let imports = keys
            .iter()
            .map(|&k| renderer.runtime().refresh_buffer(k))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut frame = renderer.begin_frame()?;
        let g = frame.graph();
        let mut import = |i: usize| g.import_buffer("GI history", &imports[i]);
        let b = DdgiBuffers {
            world: import(0)?,
            frame: import(1)?,
            rays: import(2)?,
            atlas: import(3)?,
            placement: import(4)?,
        };
        let state = if tracking.convergence_bytes() > 0 {
            Some(import(5)?)
        } else {
            None
        };
        if index == 0 {
            if let Some(handle) = state {
                g.upload_buffer(
                    "clear convergence",
                    handle,
                    0,
                    &vec![0; tracking.convergence_bytes() as usize],
                )?;
            }
            g.upload_buffer("placement", b.placement, 0, placement.initial_data())?;
            g.upload_buffer("world", b.world, 0, world)?;
            g.upload_buffer("clear", b.atlas, 0, &zero)?;
            g.export_buffer(b.world)?;
        }
        let anchor = DdgiCamera {
            previous: timeline[index.saturating_sub(1)][..3].try_into()?,
            current: pos,
        };
        let input = SceneInput::new(&meshes, &materials, &objects).with_lights(&lights);
        let lighting = DdgiLighting::from_scene(index as u32, 0, [0.; 3], input);
        if let Some(convergence) = state {
            ddgi.update_observed_camera(
                g,
                b,
                anchor,
                lighting,
                DdgiObservation {
                    convergence,
                    view_projection: view.camera.clip_from_world(),
                    scene_revision: 0,
                    delta_seconds: 1. / 60.,
                },
            )?;
            g.export_buffer(convergence)?;
        } else {
            ddgi.update_camera(g, b, anchor, lighting)?;
        }
        g.export_buffer(b.atlas)?;
        let published = g.image("publish GI", image)?;
        let field = ddgi.publish(g, b, published)?;
        let audit = index == 119 || index == 299;
        let input = input.with_ddgi(
            field,
            if audit {
                DdgiView::Indirect
            } else {
                DdgiView::Shaded
            },
        );
        let bound = frame.bind_for_view(view.id, input)?;
        let color = frame.draw_view(bound, &view)?.color;
        let token = frame.graph().readback_image("check raster camera", color)?;
        let ticket = frame.submit()?;
        let mut done = renderer
            .runtime()
            .wait_for_frame(ticket.id(), WAIT)?
            .ok_or("raster timeout")?;
        let GpuTiming::Available { elapsed, .. } =
            done.metrics().ok_or("missing raster metrics")?.gpu
        else {
            return Err("no raster timestamp".into());
        };
        writeln!(log, "{index},{}", elapsed.as_secs_f64() * 1000.)?;
        if audit {
            let mut bytes = vec![0; hdr.byte_len().unwrap() as usize];
            done.readback_into(token, &mut bytes)?;
            fs::write(out.join(format!("raster-{index}.rgba16")), bytes)?;
        }
    }
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    materials.clear(&mut rt)?;
    drop(rt);
    if !monitor.report().is_clean() {
        return Err(format!("{:?}", monitor.report()).into());
    }
    Ok(())
}
