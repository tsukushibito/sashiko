mod reduce;
use sashiko_renderer::ddgi;
pub use sashiko_renderer::{core, pbr};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use glam::Vec3;
use sashiko_renderer::core::GpuTiming;
use sashiko_renderer::{
    core::{
        capacity::{GraphRequirements, WorkingSet},
        graph::ImageDesc,
        runtime::{Runtime, VulkanConfig},
    },
    passes::pbr::PbrShaderAssets,
    pbr::DdgiView,
    pipeline::*,
};
const VIEW: [u32; 2] = [576, 444];
fn main() -> Result<()> {
    use crate::ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiPanel, DdgiPlacement, DdgiTracking, DdgiVolume,
        PreparedDdgi,
    };
    use sashiko_asset::scene::DisplayScene;
    use sashiko_renderer::core::{runtime::RuntimeConfig, vulkan::ValidationMode};
    use std::{
        fs,
        path::Path,
        time::{Duration, Instant},
    };
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 9 {
        return Err("expected fixture view seed samples mode output checkpoint masks".into());
    }
    let seed: u32 = args[3].parse()?;
    let samples: u32 = args[4].parse()?;
    let op = &args[5];
    let folder = Path::new(&args[6]);
    let checkpoint = Path::new(&args[7]);
    let masks = fs::read(&args[8])?;
    assert_eq!(masks.len(), reduce::N * 4);
    assert!([8, 12, 16].contains(&samples));
    assert!(["continuous", "restore", "audit", "timing"].contains(&op.as_str()));
    let cold = op == "continuous";
    let timing = op == "timing";
    let audit = op == "audit";
    if timing == cfg!(feature = "counters") || (cold && samples != 16) {
        return Err("capture mode does not match the binary or warm-up budget".into());
    }
    let out = Path::new(&args[1]);
    let pose = &args[2];
    let bytes = fs::read(out.join("tri.bin"))?;
    if bytes.is_empty() || !bytes.len().is_multiple_of(36) {
        return Err("invalid triangle file".into());
    }
    let triangles: Vec<[[f32; 3]; 3]> = bytes
        .as_chunks::<36>()
        .0
        .iter()
        .map(|r| {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    let k = 12 * i + 4 * j;
                    f32::from_le_bytes(r[k..k + 4].try_into().unwrap())
                })
            })
        })
        .collect();
    let world = fs::read(out.join("world.bin"))?;
    let grid = DdgiVolume::new(
        [-16.5949367, -2.5949367, -10.5949367],
        [16.5949367, 12.5949367, 10.5949367],
        [34, 16, 22],
    )?
    .with_max_ray_distance(35.)?;
    let tracking = DdgiTracking::new(grid, 11968, None, true)?.with_adaptive_sampling();
    let mut display = DisplayScene::open(&out.join("scene"), pose, VIEW, None)?;
    let view = display.camera;
    let mut cfg = RuntimeConfig::Vulkan(VulkanConfig {
        validation: if std::env::var_os("STATIC180_VALIDATE").is_some() {
            ValidationMode::Required
        } else {
            ValidationMode::Disabled
        },
        ..Default::default()
    });
    let format = cfg.shader_format();
    let dir = Path::new("crates/sashiko-renderer/standard-shaders").to_path_buf();

    let prog = GeometryPrograms::import(Technique::Forward, format, true, |m| {
        Ok(fs::read(
            dir.join(format.asset_directory())
                .join(format!("{m}.{}", format.extension())),
        )?)
    })?;

    let config = display
        .config()
        .with_shader_assets(PbrShaderAssets::from_directory(format, dir));
    let group = CameraGroup::standard(view, prog, config);
    let l = Vec3::new(-0.27263095, 0.93599215, 0.22269052).normalize();
    let u = l.cross(Vec3::Y).normalize();
    let v = l.cross(u);
    let distance = 5000.;
    let half = distance * (0.53_f32.to_radians() / 2.).tan() * std::f32::consts::PI.sqrt() / 2.;
    let panels = [DdgiPanel::new(
        (l * distance).to_array(),
        (u * half).to_array(),
        (v * half).to_array(),
        [10. * distance * distance / (4. * half * half); 3],
    )?];
    let mut setup = RendererSetup::new(group);
    setup.frames_in_flight = 6.try_into()?;
    let mut plan = setup.prepare(display.assets())?;
    use core::graph::{Binding, BindingResource, BufferDesc as Desc};
    use reduce::{HISTORY, MASK, PARTIAL, ROWS, buf};
    let placement = DdgiPlacement::tracked(tracking, &triangles)?;
    let alternate =
        DdgiPlacement::tracked(tracking.with_adaptive_chain_samples(samples)?, &triangles)?;
    let sizes = [
        world.len() as u64,
        tracking.frame_bytes(),
        tracking.ray_bytes(),
        tracking.atlas_bytes(),
        placement.initial_data().len() as u64,
        tracking.convergence_bytes(),
        MASK,
        HISTORY,
        PARTIAL,
        ROWS,
    ];
    let [w, h] = tracking.image_extent();
    let image = ImageDesc::rgba16_float(w, h);
    let hdr = ImageDesc::rgba16_float(VIEW[0], VIEW[1]);
    plan.reserve_readback("audit hdr", hdr)?;
    let prep = plan.preparation_mut();
    for &size in &sizes {
        prep.reserve_buffer(Desc { size }, 1)?;
    }
    prep.reserve_transient_image("publish GI", image)?;
    prep.add_graph_requirements(GraphRequirements {
        resources: 24,
        passes: 48,
        accesses: 180,
        initial_ranges: 32,
        bindings: 40,
        name_bytes: 3000,
        upload_bytes: sizes.iter().sum::<u64>() as usize,
        ..Default::default()
    })?;
    let programs = reduce::programs(sizes[1], sizes[4])?;
    if !timing {
        prep.reserve_dispatch("measure pixels", &programs[0])?;
        prep.reserve_dispatch("reduce counts", &programs[1])?;
    }
    plan.fit_backend(&mut cfg)?;
    let RuntimeConfig::Vulkan(mut settings) = cfg;
    settings.max_shader_bindings += 16;
    let capacity = sizes.iter().sum::<u64>() + hdr.byte_len().unwrap();
    settings.staging_bytes = settings.staging_bytes.max(capacity);
    let limits = plan.runtime_limits(Default::default())?;
    let mut rt = Runtime::try_new_vulkan_ray_query(settings, limits, WorkingSet::default())?
        .ok_or("no ray query")?;
    let vk = rt.as_vulkan().unwrap();
    let monitor = vk.validation_monitor();
    let (scene, _) = sashiko_lighting_bake::build_opaque_ray_query_scene(vk, &triangles)?;
    let mut reference = PreparedDdgi::new(scene.clone(), &placement, 1)?;
    let mut candidate = PreparedDdgi::new(scene, &alternate, 1)?;
    for (name, program) in reference
        .update_programs()
        .chain(candidate.update_programs())
        .chain(std::iter::once((
            "publish DDGI irradiance",
            &reference.programs()[3],
        )))
    {
        plan.preparation_mut().reserve_dispatch(name, program)?;
    }
    plan.prepare_runtime(&mut rt)?;
    let mut renderer = plan.begin_with_runtime(rt)?.wait()?;
    let keys = sizes
        .iter()
        .map(|&size| {
            renderer
                .runtime()
                .register_buffer("experiment", Desc { size })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    display.upload_materials(&mut renderer)?;
    renderer.prepare_assets(display.assets())?;
    let mut init: Vec<Vec<u8>> = sizes.iter().map(|&n| vec![0; n as usize]).collect();
    init[0] = world;
    init[4].copy_from_slice(placement.initial_data());
    init[6] = masks;
    let saved = [3usize, 4, 5, 7];
    if !cold {
        for i in saved {
            let file = fs::read(checkpoint.join(format!("state-{i}")))?;
            // Timing omits the seven diagnostics counters and reserved word per probe.
            let extra = if i == 4 && !cfg!(feature = "counters") {
                11968 * 32
            } else {
                0
            };
            assert_eq!(file.len(), init[i].len() + extra);
            let n = init[i].len();
            init[i].copy_from_slice(&file[..n]);
        }
    }
    let imports = keys
        .iter()
        .map(|&key| renderer.runtime().refresh_buffer(key))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut initial = renderer.begin_frame()?;
    for (buffer, data) in imports.iter().zip(&init) {
        let g = initial.graph();
        let id = g.import_buffer("initial", buffer)?;
        g.upload_buffer("initialize", id, 0, data)?;
        g.export_buffer(id)?;
    }
    let ticket = initial.submit()?;
    renderer
        .runtime()
        .wait_for_frame(ticket.id(), Duration::from_secs(60))?
        .ok_or("setup timeout")?;
    drop(ticket);
    drop(init);
    renderer.runtime().set_profiling(timing)?;
    let mut times = String::new();
    let mut queue = std::collections::VecDeque::new();
    let start = Instant::now();
    let mut boundary = start;
    for index in (if cold { 0 } else { 180 })..360u32 {
        let imports = keys
            .iter()
            .map(|&key| renderer.runtime().refresh_buffer(key))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut frame = renderer.begin_frame()?;
        let g = frame.graph();
        let ids = imports
            .iter()
            .map(|b| g.import_buffer("bench", b))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let b = DdgiBuffers {
            world: ids[0],
            frame: ids[1],
            rays: ids[2],
            atlas: ids[3],
            placement: ids[4],
        };
        let ddgi = if index < 180 {
            &mut reference
        } else {
            &mut candidate
        };
        let anchor = DdgiCamera {
            previous: [0., 5., 0.],
            current: [0., 5., 0.],
        };
        let lighting = DdgiLighting {
            frame: index,
            seed,
            sky: [0.; 3],
            panels: &panels,
        };
        ddgi.update_observed_camera(
            g,
            b,
            anchor,
            lighting,
            ddgi::DdgiObservation {
                convergence: ids[5],
                view_projection: view.camera.clip_from_world(),
                scene_revision: 0,
                delta_seconds: 1. / 60.,
            },
        )?;
        for i in [3, 4, 5] {
            g.export_buffer(ids[i])?;
        }
        let published = g.image("publish GI", image)?;
        let field = reference.publish(g, b, published)?;
        let mut reads = Vec::new();
        if timing {
            g.export_frame_image(published)?;
        } else {
            let bound =
                frame.bind_for_view(view.id, display.input().with_ddgi(field, DdgiView::Shaded))?;
            let color = frame.draw_view(bound, &view)?.color;
            let g = frame.graph();
            if index >= 179 {
                let v = g.image_view(color, 0, 0)?;
                g.dispatch(
                    "measure pixels",
                    &programs[0],
                    &[
                        Binding {
                            group: 0,
                            binding: 0,
                            resource: BindingResource::ImageView(v),
                        },
                        buf(1, ids[6], MASK),
                        buf(2, ids[7], HISTORY),
                        buf(3, ids[8], PARTIAL),
                        buf(4, ids[1], sizes[1]),
                    ],
                )?;
                g.export_buffer(ids[7])?;
                if index >= 180 {
                    g.dispatch(
                        "reduce counts",
                        &programs[1],
                        &[
                            buf(0, ids[8], PARTIAL),
                            buf(1, ids[4], sizes[4]),
                            buf(2, ids[9], ROWS),
                            buf(3, ids[1], sizes[1]),
                        ],
                    )?;
                    g.export_buffer(ids[9])?;
                }
            } else {
                g.export_frame_image(color)?;
            }
            if cold && index == 179 {
                for i in saved {
                    reads.push((
                        checkpoint.join(format!("state-{i}")),
                        sizes[i],
                        g.readback_buffer("checkpoint", ids[i], 0, sizes[i])?,
                    ));
                }
                reads.push((
                    checkpoint.join("previous.hdr"),
                    hdr.byte_len().unwrap(),
                    g.readback_image("audit hdr", color)?,
                ));
            }
            if audit && index < 182 {
                reads.push((
                    folder.join(format!("audit-{index}.hdr")),
                    hdr.byte_len().unwrap(),
                    g.readback_image("audit hdr", color)?,
                ));
                let n = 11968 * 32;
                reads.push((
                    folder.join(format!("audit-{index}.rays")),
                    n,
                    g.readback_buffer("audit counters", ids[4], sizes[4] - n, n)?,
                ));
            }
            if index == 359 {
                for (name, i) in [("pixels.bin", 7), ("rows.bin", 9)] {
                    reads.push((
                        folder.join(name),
                        sizes[i],
                        g.readback_buffer("final reduction", ids[i], 0, sizes[i])?,
                    ));
                }
            }
        }
        let ticket = frame.submit()?;
        queue.push_back((index, ticket, reads));
        // Bound frames in flight. Read back only at the checkpoint, audit or final frame.
        while queue.len() >= 3 || ((index == 179 || index == 359) && !queue.is_empty()) {
            let (number, ticket, reads) = queue.pop_front().unwrap();
            let mut result = renderer
                .runtime()
                .wait_for_frame(ticket.id(), Duration::from_secs(60))?
                .ok_or("GPU timeout")?;
            if timing {
                let Some(GpuTiming::Available { elapsed, .. }) = result.metrics().map(|m| m.gpu)
                else {
                    return Err("missing timestamp".into());
                };
                times.push_str(&format!(
                    "{},{}\n",
                    number + 1,
                    elapsed.as_secs_f64() * 1000.
                ));
            }
            for (path, n, token) in reads {
                let mut data = vec![0; n as usize];
                result.readback_into(token, &mut data)?;
                fs::write(path, data)?;
            }
        }
        if index == 179 {
            boundary = Instant::now();
        }
    }
    fs::write(
        folder.join("elapsed.csv"),
        format!(
            "warm_seconds,event_seconds\n{},{}\n",
            (boundary - start).as_secs_f64(),
            boundary.elapsed().as_secs_f64()
        ),
    )?;
    if timing {
        fs::write(folder.join("gpu-ms.csv"), times)?;
    }
    let mut rt = renderer.into_runtime()?;
    display.release(&mut rt)?;
    if !monitor.report().is_clean() {
        return Err(format!("{:?}", monitor.report()).into());
    }
    Ok(())
}
