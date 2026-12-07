mod decay;
mod decision_test;
mod flicker;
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
    if !(9..=10).contains(&args.len()) {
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
    assert!(
        [
            "continuous",
            "restore",
            "audit",
            "timing",
            "movie",
            "boundary",
            "alpha-lit",
            "alpha-dark",
            "alpha-off",
            "alpha-on",
            "decay",
            "startup",
            "response",
            "dark-reference",
            "flicker",
            "replay",
            "wake",
            "decision-test"
        ]
        .contains(&op.as_str())
    );
    let policy = match args.get(9).map(String::as_str) {
        None | Some("constant") => 0u32,
        Some("direct") => 1,
        Some("staged") => 2,
        _ => return Err("unknown sleep policy".into()),
    };
    let decay = (op == "decay").then(decay::Study::load).transpose()?;
    let alpha_prepare = matches!(op.as_str(), "alpha-lit" | "alpha-dark");
    let alpha_step = matches!(op.as_str(), "alpha-off" | "alpha-on");
    let alpha_indirect = alpha_step && std::env::var_os("STATIC180_INDIRECT").is_some();
    let flicker = op == "flicker";
    let replay = op == "replay";
    let movie = op == "movie" || flicker;
    let extended = alpha_prepare
        || alpha_step
        || matches!(
            op.as_str(),
            "boundary" | "startup" | "response" | "dark-reference" | "decay"
        );
    if extended && (samples != 16 || policy != 0) {
        return Err("boundary study requires the fixed 16-sample budget".into());
    }
    let audit_frame_bins = movie && std::env::var_os("STATIC180_AUDIT_FRAME_BINS").is_some();
    if (flicker || replay) && (policy != 0 || samples != 16) {
        return Err("flicker diagnostics require the fixed 16 budget".into());
    }
    let wake = op == "wake";
    let test = op == "decision-test";
    if (policy != 0 && (samples != 16 || !(movie || wake || test || op == "timing")))
        || ((wake || test) && policy == 0)
    {
        return Err("invalid sleep policy/mode combination".into());
    }
    let cold = alpha_prepare
        || matches!(op.as_str(), "continuous" | "startup" | "dark-reference")
        || decay.as_ref().is_some_and(|s| s.start == 0);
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
    let unlit = [DdgiPanel::new(
        (l * distance).to_array(),
        (u * half).to_array(),
        (v * half).to_array(),
        [0.; 3],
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
        if policy != 0 { reduce::WINDOWS } else { 4 },
    ];
    let [w, h] = tracking.image_extent();
    if decay.is_some()
        && sizes[5] != 4 * (384 + (3 + 1106 + 4) * reduce::PROBES) + decay::EXTRA as u64
    {
        return Err("decay mode requires build.py --decay".into());
    }
    if extended
        && decay.is_none()
        && sizes[5] != 4 * (384 + (3 + 1106 + 4 + 64 * 4) * reduce::PROBES)
    {
        return Err("extended history modes require build.py --frame-history".into());
    }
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
    let controller = if policy != 0 {
        let programs = reduce::policy_programs(&sizes, !timing)?;
        for (name, p) in ["window snapshot", "window observation", "window decision"]
            .iter()
            .zip(&programs)
        {
            prep.reserve_dispatch(name, p)?;
        }
        Some(programs)
    } else {
        None
    };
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
    if !cold && !replay {
        for i in saved {
            let file = fs::read(checkpoint.join(format!("state-{i}")))?;
            // Timing omits the seven diagnostics counters and reserved word per probe.
            let extra = if i == 4 && !cfg!(feature = "counters") {
                11968 * 32
            } else {
                0
            };
            // Earlier static180 checkpoints end immediately after the chain records.
            let n = if i == 5 && decay.is_some() {
                if file.len() + decay::EXTRA != init[i].len() {
                    return Err("decay checkpoint or renderer ABI mismatch".into());
                }
                file.len()
            } else if i == 5 && flicker {
                if file.len() + flicker::LOG_BYTES != init[i].len() {
                    return Err("expected original checkpoint and flicker build".into());
                }
                file.len()
            } else if i == 5 && file.len() + reduce::PROBES as usize * 4 == init[i].len() {
                file.len()
            } else {
                init[i].len()
            };
            assert_eq!(file.len(), n + extra);
            init[i][..n].copy_from_slice(&file[..n]);
        }
    }
    init[5][183 * 4..184 * 4].copy_from_slice(&policy.to_le_bytes());
    if let Some(s) = &decay {
        s.initialize(&mut init[5]);
    }
    if wake {
        init[5][0..4].copy_from_slice(&1u32.to_le_bytes());
        init[5][180 * 4..181 * 4].copy_from_slice(&3u32.to_le_bytes());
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
    let profile = timing || decay.is_some();
    renderer.runtime().set_profiling(profile)?;
    let mut times = String::new();
    let mut queue = std::collections::VecDeque::new();
    let start = Instant::now();
    let mut boundary = start;
    let expected = if policy == 1 {
        decision_test::EXPECT_DIRECT
    } else {
        decision_test::EXPECT_STAGED
    };
    let jobs = if replay {
        flicker::Replay::list(&folder.join("jobs.txt"))?
    } else {
        vec![]
    };
    const LIGHT_OFF: u32 = 4096;
    let end = if let Some(s) = &decay {
        s.end
    } else if extended {
        match op.as_str() {
            "boundary" => 180 + 600,
            "startup" => 1800,
            "response" => LIGHT_OFF + 1800,
            "alpha-lit" | "alpha-dark" => LIGHT_OFF,
            "alpha-off" | "alpha-on" => LIGHT_OFF + 60,
            _ => 60,
        }
    } else if replay {
        180 + u32::try_from(jobs.len())?
    } else if wake {
        182
    } else if test {
        180 + expected.len() as u32
    } else {
        360
    };
    let first = if alpha_step {
        LIGHT_OFF
    } else if cold {
        0
    } else {
        180
    };
    for index in first..end {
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
        let off = matches!(op.as_str(), "dark-reference" | "alpha-dark" | "alpha-off")
            || (op == "response" && index >= LIGHT_OFF)
            || decay
                .as_ref()
                .is_some_and(|s| (s.off..s.on).contains(&index));
        let alpha_baseline = alpha_prepare && (LIGHT_OFF - 72..LIGHT_OFF - 60).contains(&index);
        let indirect = alpha_indirect
            || alpha_baseline
            || op == "dark-reference"
            || (op == "response" && index >= LIGHT_OFF - 60)
            || decay.as_ref().is_some_and(|s| s.indirect);
        if let Some(s) = &decay {
            if s.oracle && (index == s.off || index == s.on) {
                g.upload_buffer(
                    "known lighting change",
                    ids[5],
                    180 * 4,
                    &index.to_le_bytes(),
                )?;
            }
            if s.trace {
                g.upload_buffer(
                    "clear observation log",
                    ids[5],
                    186 * 4,
                    &0u32.to_le_bytes(),
                )?;
            }
        }
        let lighting = DdgiLighting {
            frame: index,
            seed,
            sky: [0.; 3],
            panels: if off { &unlit } else { &panels },
        };
        let policy_bindings = [
            buf(0, ids[3], sizes[3]),
            buf(1, ids[5], sizes[5]),
            buf(2, ids[1], sizes[1]),
            buf(3, ids[10], sizes[10]),
        ];
        if test {
            let step = (index - 180) as usize;
            let number = 195 + 16 * step as u32;
            g.upload_buffer("synthetic frame", ids[1], 0, &number.to_le_bytes())?;
            g.upload_buffer(
                "synthetic window",
                ids[10],
                0,
                &decision_test::fixture(step),
            )?;
            g.dispatch(
                "window decision",
                &controller.as_ref().unwrap()[2],
                &policy_bindings,
            )?;
            g.export_buffer(ids[5])?;
            let token = g.readback_buffer("selected mode", ids[5], 180 * 4, 4)?;
            let ticket = frame.submit()?;
            let mut done = renderer
                .runtime()
                .wait_for_frame(ticket.id(), Duration::from_secs(60))?
                .ok_or("decision check timeout")?;
            let mut data = [0; 4];
            done.readback_into(token, &mut data)?;
            if u32::from_le_bytes(data) != expected[step] {
                return Err(format!("decision mismatch at window {}", step + 1).into());
            }
            continue;
        }
        if let Some(p) = &controller
            && (index - 180) % 16 == 0
        {
            g.dispatch("window snapshot", &p[0], &policy_bindings)?;
        }
        if replay {
            let job = &jobs[(index - 180) as usize];
            let frame_data = fs::read(checkpoint.join(format!("uniform-{}.bin", job.first)))?;
            if frame_data.len() as u64 != sizes[1] {
                return Err("invalid frame data".into());
            }
            g.upload_buffer("replay uniforms", ids[1], 0, &frame_data)?;
            let mut atlas = job.atlas(checkpoint)?;
            let tile = folder.join(format!("tile-{index}.bin"));
            if tile.try_exists()? {
                job.apply_tile(&mut atlas, &fs::read(tile)?)?;
            }
            g.upload_buffer("replay atlas", ids[3], 0, &atlas)?;
        } else {
            ddgi.update_observed_camera(
                g,
                b,
                anchor,
                lighting,
                ddgi::DdgiObservation {
                    convergence: ids[5],
                    view_projection: view.camera.clip_from_world(),
                    scene_revision: u32::from(wake && index >= 181),
                    delta_seconds: 1. / 60.,
                },
            )?;
        }
        if let Some(p) = &controller {
            g.dispatch("window observation", &p[1], &policy_bindings)?;
            if (index - 180) % 16 == 15 {
                g.dispatch("window decision", &p[2], &policy_bindings)?;
            }
            g.export_buffer(ids[10])?;
        }
        for i in [3, 4, 5] {
            g.export_buffer(ids[i])?;
        }
        let published = g.image("publish GI", image)?;
        let field = reference.publish(g, b, published)?;
        let mut reads = Vec::new();
        if timing {
            g.export_frame_image(published)?;
        } else {
            let ddgi_view = if indirect {
                DdgiView::Indirect
            } else {
                DdgiView::Shaded
            };
            let bound =
                frame.bind_for_view(view.id, display.input().with_ddgi(field, ddgi_view))?;
            let color = frame.draw_view(bound, &view)?.color;
            let g = frame.graph();
            // In the step test retain two lit HDR windows, the pre-step indirect
            // baseline and one indirect measurement every six frames after it.
            let response_sample = op == "response"
                && ((LIGHT_OFF - 300..LIGHT_OFF).contains(&index)
                    || (index >= LIGHT_OFF && (index - LIGHT_OFF).is_multiple_of(6)));
            if movie
                || replay
                || alpha_step
                || (alpha_prepare && index >= LIGHT_OFF - 72)
                || decay.as_ref().is_some_and(|s| s.frames.contains(&index))
                || matches!(op.as_str(), "startup" | "boundary" | "dark-reference")
                || response_sample
            {
                reads.push((
                    folder.join(format!("frame-{index}.hdr")),
                    hdr.byte_len().unwrap(),
                    g.readback_image("audit hdr", color)?,
                ));
            }
            if flicker {
                let n = flicker::LOG_BYTES as u64;
                for (name, i, offset, size) in [
                    ("atlas", 3, 0, sizes[3]),
                    ("uniform", 1, 0, sizes[1]),
                    ("observations", 5, sizes[5] - n, n),
                ] {
                    reads.push((
                        folder.join(format!("{name}-{index}.bin")),
                        size,
                        g.readback_buffer("flicker evidence", ids[i], offset, size)?,
                    ));
                }
            }
            if let Some(s) = &decay {
                if s.trace {
                    reads.push((
                        folder.join(format!("trace-{index}.bin")),
                        decay::TRACE,
                        g.readback_buffer(
                            "ordered observations",
                            ids[5],
                            sizes[5] - decay::TRACE,
                            decay::TRACE,
                        )?,
                    ));
                }
                if s.trace || s.off < s.end || s.scope_enabled() {
                    reads.push((
                        folder.join(format!("status-{index}.bin")),
                        36,
                        g.readback_buffer("decay status", ids[5], 180 * 4, 36)?,
                    ));
                }
            }
            if audit_frame_bins && index == 180 {
                reads.push((
                    folder.join("first-state.bin"),
                    sizes[5],
                    g.readback_buffer("frame bin audit", ids[5], 0, sizes[5])?,
                ));
            }
            if policy != 0 && (wake || (index - 180) % 16 == 15) {
                reads.push((
                    folder.join(format!("policy-{index}.bin")),
                    48,
                    g.readback_buffer("policy status", ids[5], 180 * 4, 48)?,
                ));
            }
            if replay {
                g.export_frame_image(color)?;
            } else if extended || index >= 179 {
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
                if extended || index >= 180 {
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
            if (op == "continuous" && index == 179) || (alpha_prepare && index + 1 == end) {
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
            if extended && ((index + 1).is_multiple_of(180) || index + 1 == end) {
                reads.push((
                    folder.join(format!("counts-{index}.bin")),
                    ROWS,
                    g.readback_buffer("boundary counters", ids[9], 0, ROWS)?,
                ));
            } else if index == 359 && !replay && !extended {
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
        let in_flight = if flicker || replay { 1 } else { 3 };
        while queue.len() >= in_flight || ((index == 179 || index + 1 == end) && !queue.is_empty())
        {
            let (number, ticket, reads) = queue.pop_front().unwrap();
            let mut result = renderer
                .runtime()
                .wait_for_frame(ticket.id(), Duration::from_secs(60))?
                .ok_or("GPU timeout")?;
            if profile {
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
        fs::write(folder.join("gpu-ms.csv"), &times)?;
        if policy != 0 {
            renderer.runtime().set_profiling(false)?;
            let cache = renderer.runtime().refresh_buffer(keys[5])?;
            let mut final_frame = renderer.begin_frame()?;
            let graph = final_frame.graph();
            let id = graph.import_buffer("final policy", &cache)?;
            let token = graph.readback_buffer("sleep frame", id, 191 * 4, 4)?;
            let ticket = final_frame.submit()?;
            let mut result = renderer
                .runtime()
                .wait_for_frame(ticket.id(), Duration::from_secs(60))?
                .ok_or("final policy readback timeout")?;
            let mut data = [0; 4];
            result.readback_into(token, &mut data)?;
            fs::write(folder.join("sleep-frame.bin"), data)?;
        }
    }
    if decay.is_some() {
        fs::write(folder.join("instrumented-gpu-ms.csv"), times)?;
    }
    let mut rt = renderer.into_runtime()?;
    display.release(&mut rt)?;
    if !monitor.report().is_clean() {
        return Err(format!("{:?}", monitor.report()).into());
    }
    Ok(())
}
