//! Driver for verification/references/ddgi/evaluate_lucy.py. Keep readback in separate submissions.
use sashiko_renderer_pbr::{
    core::{
        GpuTiming,
        graph::{BufferDesc, GraphCapacity, GraphPool, PassHandle},
        vulkan::{FrameCapacity, Submission, ValidationMode},
    },
    ddgi::{
        DdgiBuffers, DdgiPanel, DdgiPlacement, DdgiVolume, FRAME_BYTES, MAX_PANELS, PreparedDdgi,
    },
};
use std::{
    collections::VecDeque,
    error::Error,
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
struct PendingSample {
    frame: u32,
    build_ms: f64,
    update: Submission,
    capture: Submission,
    samples: PassHandle,
    oracle: Option<(PassHandle, PassHandle)>,
}

const TIMEOUT: Duration = Duration::from_secs(60);
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let directory = args.next().ok_or("expected fixture directory")?;
    let seed = args
        .next()
        .map(|s| s.to_string_lossy().parse())
        .transpose()?
        .unwrap_or(0);
    let warmup = args
        .next()
        .map(|s| s.to_string_lossy().parse())
        .transpose()?
        .unwrap_or(0);
    run(
        Path::new(&directory),
        ValidationMode::default(),
        seed,
        warmup,
    )
}
fn run(dir: &Path, validation: ValidationMode, seed: u32, warmup: u32) -> Result<()> {
    let raw = fs::read(dir.join("triangles.bin"))?;
    let (records, tail) = raw.as_chunks::<36>();
    if !tail.is_empty() {
        return Err("truncated triangle".into());
    }
    let triangles: Vec<[[f32; 3]; 3]> = records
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
    let world = fs::read(dir.join("world.bin"))?;
    let receivers = fs::read(dir.join("receivers.bin"))?;
    let patch_bytes = fs::read_to_string(dir.join("patch-count.txt"))?
        .trim()
        .parse::<usize>()?
        .checked_mul(32)
        .ok_or("patch count overflow")?;
    if world.len() != 32 * triangles.len()
        || receivers.is_empty()
        || !receivers.len().is_multiple_of(64 * 32)
        || patch_bytes == 0
        || patch_bytes > receivers.len()
    {
        return Err("invalid prepared DDGI inputs".into());
    }
    let prepared = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        validation,
    )?;
    let (mut rt, scene) = (prepared.runtime, prepared.scene);
    let monitor = rt.validation_monitor();
    let device = rt.device_info();
    let mut settings = fs::File::create(dir.join("device.txt"))?;
    writeln!(
        settings,
        "{}\n{}\n{}",
        device.name,
        device.driver_info.as_deref().unwrap_or("unknown"),
        device.driver_version_raw
    )?;
    let source = fs::read_to_string(dir.join("volume.txt"))?;
    let mut fields = source.split_whitespace();
    let mut corner = || -> Result<[f32; 3]> {
        let mut result = [0.; 3];
        for n in &mut result {
            *n = fields.next().ok_or("missing volume bound")?.parse()?;
        }
        Ok(result)
    };
    let (min, max) = (corner()?, corner()?);
    let mut counts = [0; 3];
    for n in &mut counts {
        *n = fields.next().ok_or("missing probe count")?.parse()?;
    }
    let grid = DdgiVolume::new(min, max, counts)?;
    let grid = match fields.next() {
        Some(distance) => grid.with_max_ray_distance(distance.parse()?)?,
        None => grid,
    };
    if fields.next().is_some() {
        return Err("extra volume fields".into());
    }
    let source = fs::read_to_string(dir.join("lights.txt"))?;
    let snapshots = source
        .lines()
        .map(|line| -> Result<_> {
            let floats: Vec<f32> = line
                .split_whitespace()
                .map(str::parse)
                .collect::<std::result::Result<_, _>>()?;
            let (sky, lights) = floats.split_at_checked(3).ok_or("missing sky")?;
            let (records, tail) = lights.as_chunks::<12>();
            if !tail.is_empty() || records.len() > MAX_PANELS {
                return Err("invalid panel list".into());
            }
            let panels = records
                .iter()
                .map(|r| {
                    DdgiPanel::new(
                        r[..3].try_into().unwrap(),
                        r[3..6].try_into().unwrap(),
                        r[6..9].try_into().unwrap(),
                        r[9..].try_into().unwrap(),
                    )
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((<[f32; 3]>::try_from(sky)?, panels))
        })
        .collect::<Result<Vec<_>>>()?;
    if snapshots.len() != 240 {
        return Err("expected 240 lighting snapshots".into());
    }
    let placement = DdgiPlacement::fixed(grid, &triangles)?;
    let volume = PreparedDdgi::new(scene, &placement, u32::try_from(receivers.len() / 2048)?)?;
    let graph = GraphCapacity {
        upload_bytes: world
            .len()
            .max(grid.atlas_bytes() as usize)
            .max(receivers.len())
            .max(placement.initial_data().len()),
        resources: 10,
        passes: 12,
        accesses: 40,
        bindings: 32,
        draws: 0,
        attachments: 0,
        dependencies: 20,
        initial_ranges: 16,
        name_bytes: 512,
        edges: 64,
        segments: 64,
        readers: 32,
        raster_constant_words: Some(0),
    };
    rt.prepare_working_set(
        FrameCapacity {
            graph,
            ..Default::default()
        },
        &[],
    )?;
    rt.prepare_compute_programs(volume.programs())?;
    // Upload provenance pins the immutable scene and receiver graphs. Allow
    // the previous frame parameter upload plus both current submissions.
    let mut pool = GraphPool::new(graph, 9)?;
    let sizes = [
        world.len() as u64,
        FRAME_BYTES,
        grid.ray_bytes(),
        grid.atlas_bytes(),
        receivers.len() as u64,
        receivers.len() as u64,
        placement.initial_data().len() as u64,
    ];
    let names = [
        "scene",
        "frame",
        "rays",
        "atlas",
        "receivers",
        "samples",
        "placement",
    ];
    let buffers = names
        .iter()
        .zip(sizes)
        .map(|(name, size)| rt.create_buffer(name, BufferDesc { size }))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (index, bytes) in [
        (0, &world[..]),
        (6, placement.initial_data()),
        (3, &vec![0; grid.atlas_bytes() as usize][..]),
        (4, &receivers[..]),
    ] {
        let mut g = pool.begin()?;
        let dst = g.import_buffer(names[index], &buffers[index])?;
        g.upload_buffer("initialize", dst, 0, bytes)?;
        g.export_buffer(dst)?;
        rt.submit(&g.compile()?)?
            .wait(TIMEOUT)?
            .ok_or("DDGI upload timeout")?;
    }
    let stats = rt.memory_stats()?;
    writeln!(
        settings,
        "{}\n{}\n{}\n{}",
        stats.registered_logical_bytes,
        stats.vma_allocation_bytes,
        stats.vma_block_bytes,
        prepared.acceleration_allocation_bytes
    )?;
    rt.set_profiling(true)?;
    let mut series = fs::File::create(dir.join("patches.bin"))?;
    let mut times = fs::File::create(dir.join("frames.csv"))?;
    writeln!(
        times,
        "frame,gpu_ms,cpu_build_compile_ms,cpu_prepare_record_submit_ms"
    )?;
    let mut readback = vec![0; receivers.len()];
    let mut retire = |sample: PendingSample| -> Result<()> {
        let PendingSample {
            frame,
            build_ms,
            mut update,
            mut capture,
            samples: token,
            oracle,
        } = sample;
        let snapshot = frame == 119 || frame == 239;
        let len = if snapshot {
            readback.len()
        } else {
            patch_bytes
        };
        let done = update.wait(TIMEOUT)?.ok_or("DDGI update timeout")?;
        let metrics = done.metrics().ok_or("missing DDGI metrics")?;
        let GpuTiming::Available { elapsed, .. } = metrics.gpu else {
            return Err("GPU timestamp unavailable".into());
        };
        let cpu = metrics.cpu_prepare + metrics.cpu_record + metrics.cpu_submit;
        writeln!(
            times,
            "{frame},{:.6},{build_ms:.6},{:.6}",
            elapsed.as_secs_f64() * 1000.,
            cpu.as_secs_f64() * 1000.
        )?;
        let mut result = capture.wait(TIMEOUT)?.ok_or("DDGI capture timeout")?;
        result.readback_into(token, &mut readback[..len])?;
        if let Some((rays, atlas)) = oracle {
            let mut ray_bytes = [0; 256 * 32];
            let mut atlas_bytes = [0; 321 * 16];
            result.readback_into(rays, &mut ray_bytes)?;
            result.readback_into(atlas, &mut atlas_bytes)?;
            if frame == 0 {
                fs::write(dir.join("oracle-rays.bin"), ray_bytes)?;
                fs::write(dir.join("oracle-atlas.bin"), atlas_bytes)?;
            } else {
                fs::write(dir.join("probe-232-frame-101-rays.bin"), ray_bytes)?;
            }
        }
        series.write_all(&readback[..patch_bytes])?;
        if snapshot {
            fs::write(dir.join(format!("frame-{frame}.bin")), &readback)?;
        }
        Ok(())
    };
    // Keep two lighting generations in flight. The evaluation observer only
    // waits to reclaim its bounded slots or consume the final measurements.
    let mut pending = VecDeque::with_capacity(2);
    for update_index in 0..240u32.checked_add(warmup).ok_or("warmup overflow")? {
        // Capture the cleared-atlas oracle first. Settle the field under the
        // initial lighting before the measured static and dimming windows.
        let frame = update_index.saturating_sub(warmup);
        if pending.len() == 2 {
            retire(pending.pop_front().unwrap())?;
        }
        let start = Instant::now();
        let mut g = pool.begin()?;
        let mut import = |i: usize| -> Result<_> {
            Ok(g.import_buffer(names[i], &rt.refresh_buffer(buffers[i].key())?)?)
        };
        let b = DdgiBuffers {
            world: import(0)?,
            placement: import(6)?,
            frame: import(1)?,
            rays: import(2)?,
            atlas: import(3)?,
        };
        let receivers_buffer = import(4)?;
        let output = import(5)?;
        let (sky, panels) = &snapshots[frame as usize];
        volume.update(
            &mut g,
            b,
            sashiko_renderer_pbr::ddgi::DdgiLighting::from_panels(
                update_index,
                seed,
                sashiko_renderer_pbr::ddgi::DdgiSky::Ambient(*sky),
                panels,
            ),
        )?;
        if update_index != 0 && frame == 0 {
            g.export_buffer(b.atlas)?;
            rt.submit(&g.compile()?)?
                .wait(TIMEOUT)?
                .ok_or("warmup timeout")?;
            continue;
        }
        volume.sample(&mut g, b, receivers_buffer, output)?;
        if matches!(frame, 0 | 101) {
            g.export_buffer(b.rays)?;
        }
        g.export_buffer(b.atlas)?;
        g.export_buffer(output)?;
        let compiled = g.compile()?;
        let build_ms = start.elapsed().as_secs_f64() * 1000.;
        let update = rt.submit(&compiled)?;
        drop(compiled);
        let mut g = pool.begin()?;
        let samples = g.import_buffer("samples", &update.export_buffer(output)?)?;
        let snapshot = frame == 119 || frame == 239;
        let len = if snapshot {
            receivers.len()
        } else {
            patch_bytes
        };
        let token = g.readback_buffer("capture receivers", samples, 0, len as u64)?;
        let oracle = if matches!(frame, 0 | 101) {
            let probe = u64::from((if frame == 0 { 219 } else { 232 }).min(grid.probe_count() - 1));
            let rays = g.import_buffer("trace samples", &update.export_buffer(b.rays)?)?;
            let atlas = g.import_buffer("directional texels", &update.export_buffer(b.atlas)?)?;
            Some((
                g.readback_buffer("oracle rays", rays, probe * 256 * 32, 256 * 32)?,
                g.readback_buffer("oracle atlas", atlas, probe * 321 * 16, 321 * 16)?,
            ))
        } else {
            None
        };
        let capture = rt.submit(&g.compile()?)?;
        pending.push_back(PendingSample {
            frame,
            build_ms,
            update,
            capture,
            samples: token,
            oracle,
        });
    }
    for sample in pending {
        retire(sample)?;
    }
    drop(volume);
    drop(rt);
    let report = monitor.report();
    if !report.is_clean()
        || (validation == ValidationMode::Required
            && (report.core_validation != Some(true)
                || report.synchronization_validation != Some(true)))
    {
        return Err(format!("DDGI validation: {report:?}").into());
    }
    writeln!(settings, "{validation:?}")?;
    Ok(())
}
