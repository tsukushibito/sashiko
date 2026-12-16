//! Offline matched-camera Sponza evaluation. Observer time is separate from the GI update.
#[path = "sponza_ddgi/raster.rs"]
mod raster;
use sashiko_renderer::{
    core::{
        GpuTiming,
        graph::{BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiObservation, DdgiPanel, DdgiPlacement, DdgiSky,
        DdgiTraceMode, DdgiTracking, DdgiVolume, PreparedDdgi, SdfGrid, SdfWorld,
    },
};
use std::{error::Error, fs, io::Write, path::Path, time::Duration};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOCATOR: sashiko_renderer::core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer::core::measurement::CountingAllocator::new(std::alloc::System);
const WAIT: Duration = Duration::from_secs(60);
const PIXELS: usize = 144 * 111;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [src, out, options @ ..] = args.as_slice() else {
        return Err(
            "expected fixture, output and optional --adgi or --regional-history, --rough-reflections --budget --variability --raster --rough-metal --cook-sdf --trace=auto|hardware|sdf --sdf-reference".into(),
        );
    };
    let (mut raster, mut adgi, mut budgeted, mut variability) = (false, false, false, false);
    let mut regional = false;
    let mut reflections = false;
    let mut metal = false;
    let mut trace = DdgiTraceMode::Auto;
    let mut cook_sdf = false;
    let mut sdf_reference = false;
    for option in options {
        match option.as_str() {
            "--raster" => raster = true,
            "--trace=auto" => trace = DdgiTraceMode::Auto,
            "--trace=sdf" => trace = DdgiTraceMode::Sdf,
            "--trace=hardware" => trace = DdgiTraceMode::Hardware,
            "--cook-sdf" => cook_sdf = true,
            "--sdf-reference" => sdf_reference = true,
            "--regional-history" => regional = true,
            "--rough-reflections" => reflections = true,
            "--rough-metal" => metal = true,
            "--adgi" => adgi = true,
            "--budget" => budgeted = true,
            "--variability" => variability = true,
            _ => return Err(format!("unknown option {option}").into()),
        }
    }
    let src = Path::new(src);
    let out = Path::new(out);
    fs::create_dir_all(out)?;
    let bytes = fs::read(src.join("triangles.bin"))?;
    let (records, tail) = bytes.as_chunks::<36>();
    if !tail.is_empty() {
        return Err("invalid triangle input".into());
    }
    let triangles: Vec<_> = records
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
    if cook_sdf {
        let grid = sashiko_lighting::sdf::cook_ddgi_sdf(&triangles, 0.125, false)?;
        fs::write(out.join("scene.sdf"), grid.bytes())?;
        return Ok(());
    }
    if !raster && options.iter().any(|s| s.starts_with("--trace=")) {
        return Err("--trace requires --raster".into());
    }
    let world = fs::read(src.join("world.bin"))?;
    let receivers = fs::read(src.join("receivers.bin"))?;
    if world.len() != triangles.len() * 32
        || receivers.len() != (5 * PIXELS).next_multiple_of(64) * 32
    {
        return Err("invalid input size".into());
    }
    let timeline = fs::read_to_string(src.join("route.txt"))?
        .lines()
        .map(|line| -> Result<[f32; 4]> {
            let row: Vec<f32> = line
                .split_whitespace()
                .map(str::parse)
                .collect::<std::result::Result<_, _>>()?;
            Ok(row.try_into().map_err(|_| "invalid camera snapshot")?)
        })
        .collect::<Result<Vec<_>>>()?;
    if timeline.len() != 1500 {
        return Err("expected 1500 frames".into());
    }
    let validation = ValidationMode::default();
    let grid =
        DdgiVolume::new([-6., -4., -5.], [6., 4., 5.], [13, 9, 11])?.with_max_ray_distance(35.)?;
    let (near, far) = if budgeted {
        (256, 96)
    } else {
        (grid.probe_count(), grid.probe_count())
    };
    let mut config = DdgiTracking::new(grid, near, Some((3, far)), true)?;
    if sdf_reference {
        if !raster || !(regional || reflections) || trace == DdgiTraceMode::Hardware {
            return Err("--sdf-reference requires raster regional SDF or Auto".into());
        }
        config = config.with_sdf_reference_schedule();
    }
    if (reflections || metal) && !raster {
        return Err("--rough-reflections and --rough-metal require --raster".into());
    }
    if regional || reflections {
        if adgi || variability {
            return Err("regional history selects its own sampling and history".into());
        }
        config = if reflections {
            config.with_rough_reflections()
        } else {
            config.with_regional_history()
        };
    }
    if adgi {
        config = config.with_adaptive_sampling();
    }
    if variability {
        config = config.with_variability(0.05)?;
    }
    if raster {
        return raster::measure(
            out,
            &triangles,
            &world,
            &timeline,
            config,
            raster::Options {
                validation,
                metal,
                trace,
                sdf: out.join("scene.sdf"),
                allow_sdf: !adgi && !variability,
            },
        );
    }
    let placement = DdgiPlacement::tracked(config, &triangles)?;
    let prepared = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        sashiko_renderer::core::vulkan::RuntimeConfig {
            staging_bytes: (world
                .len()
                .max(receivers.len())
                .max(placement.initial_data().len()) as u64)
                .max(config.atlas_bytes()),
            ..Default::default()
        },
        validation,
    )?;
    let mut rt = prepared.runtime;
    let monitor = rt.validation_monitor();
    let device = rt.device_info();
    fs::write(
        out.join("device.txt"),
        format!(
            "{}\n{}\n{validation:?}\n",
            device.name,
            device.driver_info.as_deref().unwrap_or("unknown")
        ),
    )?;
    let mut ddgi = PreparedDdgi::new(
        prepared.scene,
        &placement,
        (receivers.len() / 2048).try_into()?,
    )?;
    let cap = GraphCapacity {
        upload_bytes: world
            .len()
            .max(config.atlas_bytes() as usize)
            .max(receivers.len())
            .max(placement.initial_data().len()),
        ..Default::default()
    };
    rt.prepare_working_set(
        FrameCapacity {
            graph: cap,
            ..Default::default()
        },
        &[],
    )?;
    rt.prepare_compute_programs(ddgi.programs())?;
    let mut pool = GraphPool::new(cap, 8)?;
    let mut sizes = vec![
        world.len() as u64,
        config.frame_bytes(),
        config.ray_bytes(),
        config.atlas_bytes(),
        receivers.len() as u64,
        receivers.len() as u64,
        placement.initial_data().len() as u64,
    ];
    if config.convergence_bytes() > 0 {
        sizes.push(config.convergence_bytes());
    }
    let buffers = sizes
        .into_iter()
        .map(|size| rt.create_buffer("Sponza evaluation", BufferDesc { size }))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let initial_convergence = vec![0; config.convergence_bytes() as usize];
    for (i, data) in [
        (0, &world[..]),
        (6, placement.initial_data()),
        (3, &vec![0; config.atlas_bytes() as usize]),
        (4, &receivers[..]),
    ]
    .into_iter()
    .chain((!initial_convergence.is_empty()).then_some((7, initial_convergence.as_slice())))
    {
        let mut g = pool.begin()?;
        let dst = g.import_buffer("initial state", &buffers[i])?;
        g.upload_buffer("initialize", dst, 0, data)?;
        g.export_buffer(dst)?;
        rt.submit(&g.compile()?)?
            .wait(WAIT)?
            .ok_or("upload timeout")?;
    }
    rt.set_profiling(true)?;
    let mut metrics = fs::File::create(out.join("frames.csv"))?;
    writeln!(metrics, "frame,update_gpu_ms")?;
    let mut history = fs::File::create(out.join("response.bin"))?;
    let mut pixels = vec![0; 5 * PIXELS * 32];
    for (index, &[x, y, z, enabled]) in timeline.iter().enumerate() {
        let frame = index as u32;
        let make_panel = |x, scale| {
            DdgiPanel::new(
                [x, 10.431109, -0.559192],
                [2.5, 0., 0.],
                [0., 0., 0.5],
                [16. * scale; 3],
            )
        };
        let panels = [make_panel(-4.739024, enabled)?, make_panel(2.899622, 1.)?];
        let previous = timeline[index.saturating_sub(1)][..3].try_into()?;
        let mut g = pool.begin()?;
        let mut import = |i: usize| -> Result<_> {
            Ok(g.import_buffer("DDGI", &rt.refresh_buffer(buffers[i].key())?)?)
        };
        let b = DdgiBuffers {
            world: import(0)?,
            frame: import(1)?,
            rays: import(2)?,
            atlas: import(3)?,
            placement: import(6)?,
        };
        let camera = DdgiCamera {
            previous,
            current: [x, y, z],
        };
        let lighting = DdgiLighting {
            sun: sashiko_renderer::pbr::Sun::OFF,
            lights: &[],
            frame,
            seed: 0,
            sky: DdgiSky::Ambient([0.; 3]),
            panels: &panels,
        };
        if config.convergence_bytes() > 0 {
            let convergence = import(7)?;
            let view = raster::camera([x, y, z], index)?.camera;
            ddgi.update_observed_camera(
                &mut g,
                b,
                camera,
                lighting,
                DdgiObservation {
                    convergence,
                    view_projection: view.clip_from_world(),
                    scene_revision: 0,
                    delta_seconds: 1. / 60.,
                },
            )?;
            g.export_buffer(convergence)?;
        } else {
            ddgi.update_camera(&mut g, b, camera, lighting)?;
        }
        g.export_buffer(b.frame)?;
        g.export_buffer(b.atlas)?;
        let mut update = rt.submit(&g.compile()?)?;
        let done = update.wait(WAIT)?.ok_or("update timeout")?;
        let GpuTiming::Available { elapsed, .. } = done.metrics().ok_or("missing metrics")?.gpu
        else {
            return Err("no GPU timestamp".into());
        };
        writeln!(metrics, "{frame},{:.6}", elapsed.as_secs_f64() * 1000.)?;
        let mut g = pool.begin()?;
        let mut import = |i: usize| -> Result<_> {
            Ok(g.import_buffer("DDGI", &rt.refresh_buffer(buffers[i].key())?)?)
        };
        let b = DdgiBuffers {
            world: import(0)?,
            frame: import(1)?,
            rays: import(2)?,
            atlas: import(3)?,
            placement: import(6)?,
        };
        let r = import(4)?;
        let s = import(5)?;
        ddgi.sample(&mut g, b, r, s)?;
        let capture = g.readback_buffer("camera samples", s, 0, pixels.len() as u64)?;
        let mut observed = rt
            .submit(&g.compile()?)?
            .wait(WAIT)?
            .ok_or("observer timeout")?;
        observed.readback_into(capture, &mut pixels)?;
        for p in pixels[4 * PIXELS * 32..]
            .as_chunks::<32>()
            .0
            .iter()
            .step_by(17)
        {
            history.write_all(&p[..12])?;
        }
        if let Some(view) = match frame {
            119 => Some(0),
            134 => Some(1),
            149 => Some(2),
            164 => Some(3),
            179 | 299 | 539 | 1499 => Some(4),
            _ => None,
        } {
            fs::write(
                out.join(format!("frame-{frame}.bin")),
                &pixels[view * PIXELS * 32..(view + 1) * PIXELS * 32],
            )?;
        }
    }
    drop(ddgi);
    drop(rt);
    let report = monitor.report();
    if !report.is_clean()
        || (validation == ValidationMode::Required
            && (report.core_validation != Some(true)
                || report.synchronization_validation != Some(true)))
    {
        return Err(format!("{report:?}").into());
    }
    Ok(())
}
