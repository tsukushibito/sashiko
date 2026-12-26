#![cfg(feature = "vulkan")]
#[path = "ddgi_tracking/coverage.rs"]
mod coverage;
#[path = "ddgi_tracking/sky.rs"]
mod sky;
use sashiko_renderer_pbr::{
    core::{
        GpuTiming,
        graph::{BufferDesc, GraphCapacity, GraphPool},
        vulkan::{FrameCapacity, ValidationMode},
    },
    ddgi::{
        DdgiBuffers, DdgiCamera, DdgiLighting, DdgiPanel, DdgiPlacement, DdgiSky, DdgiTracking,
        DdgiVolume, PreparedDdgi,
    },
};
use std::{error::Error, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const WAIT: Duration = Duration::from_secs(30);
type Triangle = [[f32; 3]; 3];

/// Six outward-facing quads, two triangles per face. Normals and TLAS primitive
/// indices use the same order, including backface hits inside closed solids.
fn solid(lo: [f32; 3], hi: [f32; 3], triangles: &mut Vec<Triangle>, materials: &mut Vec<u8>) {
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for positive in [false, true] {
            let mut corners = [lo; 4];
            for (i, c) in corners.iter_mut().enumerate() {
                c[axis] = if positive { hi[axis] } else { lo[axis] };
                if i == 1 || i == 2 {
                    c[u] = hi[u];
                }
                if i >= 2 {
                    c[v] = hi[v];
                }
            }
            let mut normal = [0f32; 4];
            normal[axis] = if positive { 1. } else { -1. };
            for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
                let tri = if positive { [a, b, c] } else { [a, c, b] };
                triangles.push(tri.map(|i| corners[i]));
                materials.extend(
                    normal
                        .into_iter()
                        .chain([0.7, 0.7, 0.7, 0.])
                        .flat_map(f32::to_le_bytes),
                );
            }
        }
    }
}

struct Measurement {
    lit: f32,
    dark: f32,
    update_ms: [f64; 2],
    moving_ms: [f64; 2],
}

fn run(
    relocate: bool,
    budget: u32,
    far_budget: Option<u32>,
    validation: ValidationMode,
) -> Result<Measurement> {
    let mut triangles = Vec::new();
    let mut world = Vec::new();
    solid(
        [-0.01, -6., -6.],
        [0.04, 6., 6.],
        &mut triangles,
        &mut world,
    );
    solid(
        [0.44, -2., 0.43],
        [0.52, 2., 0.53],
        &mut triangles,
        &mut world,
    );
    solid(
        [-1.04, -6., -6.],
        [-0.99, 6., 6.],
        &mut triangles,
        &mut world,
    );
    let built = sashiko_lighting::prepare_opaque_ray_query_scene(
        &triangles,
        Default::default(),
        validation,
    )?;
    let (mut rt, scene) = (built.runtime, built.scene);
    let monitor = rt.validation_monitor();
    let grid = DdgiVolume::new([-1.; 3], [1.; 3], [5; 3])?;
    let config = DdgiTracking::new(grid, budget, far_budget.map(|b| (2, b)), relocate)?;
    let placement = DdgiPlacement::tracked(config, &triangles)?;
    let mut ddgi = PreparedDdgi::new(scene, &placement, 1)?;
    let cap = GraphCapacity {
        upload_bytes: config.atlas_bytes() as usize + placement.initial_data().len() + 8192,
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
    let sizes = [
        world.len() as u64,
        config.frame_bytes(),
        config.ray_bytes(),
        config.atlas_bytes(),
        2048,
        2048,
        placement.initial_data().len() as u64,
    ];
    let buffers = sizes
        .into_iter()
        .map(|size| rt.create_buffer("DDGI test buffer", BufferDesc { size }))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut receivers = Vec::new();
    for i in 0..64 {
        let sign = if i < 32 { -1. } else { 1. };
        let z = (i % 32) as f32 / 64. - 0.25;
        receivers.extend(
            [0.06f32 * sign, 0., z, 0., sign, 0., 0., 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
    }
    let mut g = pool.begin()?;
    for (id, bytes) in [
        (0, &world[..]),
        (6, placement.initial_data()),
        (3, &vec![0; config.atlas_bytes() as usize]),
        (4, &receivers),
    ] {
        let dst = g.import_buffer("initialize", &buffers[id])?;
        g.upload_buffer("initialize", dst, 0, bytes)?;
        g.export_buffer(dst)?;
    }
    rt.submit(&g.compile()?)?
        .wait(WAIT)?
        .ok_or("initialization timeout")?;
    let panel = DdgiPanel::new([-0.6, 0.2, 0.], [0., 0.25, 0.], [0., 0., 0.25], [6.; 3])?;
    let mut times = Vec::new();
    let mut moving = Vec::new();
    let mut previous_atlas = Vec::new();
    let (mut lit, mut dark) = (0., 0.);
    rt.set_profiling(true)?;
    let anchor = |frame: u32| match frame {
        80 => [0.55, 0., 0.],
        81 => [-9.6, 0., 0.],
        83.. => [0.24 * (4. - ((frame - 83) % 16).abs_diff(8) as f32), 0., 0.],
        _ => [0.; 3],
    };
    // At 25 of 125 slots per frame, 16 visits are still in the SDK's
    // brightness-limited startup. Measure leakage after 256 visits per slot.
    let warmup = 256 * 125 / budget;
    for update in 0u32..warmup + 147 {
        let frame = update.saturating_sub(warmup);
        let current = anchor(frame);
        let previous = anchor(frame.saturating_sub(1));
        let mut g = pool.begin()?;
        let mut import = |i: usize| -> Result<_> {
            Ok(g.import_buffer("DDGI input", &rt.refresh_buffer(buffers[i].key())?)?)
        };
        let b = DdgiBuffers {
            world: import(0)?,
            placement: import(6)?,
            frame: import(1)?,
            rays: import(2)?,
            atlas: import(3)?,
        };
        ddgi.update_camera(
            &mut g,
            b,
            DdgiCamera { previous, current },
            DdgiLighting {
                sun: sashiko_renderer_pbr::pbr::Sun::OFF,
                lights: &[],
                frame: update,
                seed: 0,
                sky: DdgiSky::Ambient([0.; 3]),
                panels: &[panel],
            },
        )?;
        g.export_buffer(b.atlas)?;
        g.export_buffer(b.frame)?;
        let mut ticket = rt.submit(&g.compile()?)?;
        let done = ticket.wait(WAIT)?.ok_or("update timeout")?;
        let GpuTiming::Available { elapsed, .. } = done.metrics().ok_or("no metrics")?.gpu else {
            return Err("missing timing".into());
        };
        if update < warmup {
            continue;
        }
        if (16..80).contains(&frame) {
            times.push(elapsed.as_secs_f64() * 1000.);
        }
        if frame >= 83 {
            moving.push(elapsed.as_secs_f64() * 1000.);
            continue;
        }
        if frame < 79 {
            continue;
        }
        let mut g = pool.begin()?;
        let mut import = |i: usize| -> Result<_> {
            Ok(g.import_buffer("DDGI input", &rt.refresh_buffer(buffers[i].key())?)?)
        };
        let a = import(3)?;
        let f = import(1)?;
        let r = import(4)?;
        let s = import(5)?;
        let world = import(0)?;
        let rays = import(2)?;
        let placement = import(6)?;
        // sample() consumes atlas and frame only.
        ddgi.sample(
            &mut g,
            DdgiBuffers {
                atlas: a,
                frame: f,
                world,
                rays,
                placement,
            },
            r,
            s,
        )?;
        let receiver = g.readback_buffer("receivers", s, 0, 2048)?;
        let history = g.readback_buffer("atlas", a, 0, config.atlas_bytes())?;
        let schedule = g.readback_buffer("assignments", f, 0, config.frame_bytes())?;
        let mut complete = rt
            .submit(&g.compile()?)?
            .wait(WAIT)?
            .ok_or("readback timeout")?;
        let mut bytes = vec![0; config.atlas_bytes() as usize];
        complete.readback_into(history, &mut bytes)?;
        let mut params = vec![0; config.frame_bytes() as usize];
        complete.readback_into(schedule, &mut params)?;
        let mut values = [0; 2048];
        complete.readback_into(receiver, &mut values)?;
        let number =
            |data: &[u8], i: usize| f32::from_le_bytes(data[4 * i..4 * i + 4].try_into().unwrap());
        let probe_words = 321 * 4;
        if frame == 79 {
            for (p, name) in [(62, "wall"), (88, "column")] {
                let offset: [f32; 3] =
                    std::array::from_fn(|i| number(&bytes, p * probe_words + 320 * 4 + i));
                let valid = number(&bytes, p * probe_words + 320 * 4 + 3);
                eprintln!("{name} relocation={relocate} offset={offset:?} valid={valid}");
                if relocate {
                    assert!(
                        offset.iter().map(|x| (x / 0.48).powi(2)).sum::<f32>() <= 0.45 * 0.45
                            && offset.iter().any(|x| x.abs() > 0.01)
                    );
                    assert_eq!(valid, 1.);
                } else {
                    assert_eq!(offset, [0.; 3]);
                    assert_eq!(valid, -1.);
                }
            }
            for i in 0..64 {
                let v = number(&values, i * 8);
                if i < 32 {
                    lit += v / 32.;
                } else {
                    dark += v / 32.;
                }
            }
        } else {
            let mut retained = 0;
            let mut reset = 0;
            for (p, cell) in bytes.as_chunks::<{ 321 * 16 }>().0.iter().enumerate() {
                let begin = 4 * p + sashiko_renderer_pbr::ddgi::FRAME_BYTES as usize;
                let entry = u32::from_le_bytes(params[begin..begin + 4].try_into().unwrap());
                let new = frame != 80 || p % 5 == 0;
                assert_eq!(entry >> 31, u32::from(new));
                if entry & 0x7fff_ffff != 0 {
                    continue;
                }
                if new {
                    assert!(cell[..320 * 16].iter().all(|v| *v == 0));
                    assert_eq!(number(cell, 320 * 4 + 3), 0.);
                    reset += 1;
                } else {
                    if cell != &previous_atlas[p * 321 * 16..(p + 1) * 321 * 16] {
                        // A retained cell may move in response to newly exposed neighbours.
                        assert!(relocate && cell[..320 * 16].iter().all(|v| *v == 0));
                        assert_eq!(number(cell, 320 * 4 + 3), 0.);
                    }
                    retained += 1;
                }
            }
            if config.updates() < config.probes() {
                if frame == 80 {
                    assert!(retained > 0 && reset > 0);
                } else {
                    assert_eq!(reset, (config.probes() - config.updates()) as usize);
                }
            }
        }
        previous_atlas = bytes;
    }
    drop(ddgi);
    drop(rt);
    let report = monitor.report();
    assert!(report.is_clean());
    if validation == ValidationMode::Required {
        assert_eq!(
            (report.core_validation, report.synchronization_validation),
            (Some(true), Some(true))
        );
    }
    times.sort_by(f64::total_cmp);
    moving.sort_by(f64::total_cmp);
    Ok(Measurement {
        lit,
        dark,
        moving_ms: [moving[moving.len() / 2], moving[moving.len() * 95 / 100]],
        update_ms: [times[times.len() / 2], times[times.len() * 95 / 100]],
    })
}

#[test]
#[ignore = "requires Vulkan Ray Query and GPU timestamps"]
fn scrolling_history_and_wall_relocation() -> Result<()> {
    let mode = ValidationMode::default();
    let original = run(false, 25, None, mode)?;
    let moved = run(true, 25, None, mode)?;
    let full = run(true, 125, None, mode)?;
    let cascades = run(true, 25, Some(8), mode)?;
    let all = run(true, 125, Some(125), mode)?;
    for sample in [&original, &moved, &full, &cascades, &all] {
        eprintln!(
            "lit={} dark={} stationary {:?}, moving GPU p50/p95 ms {:?}",
            sample.lit, sample.dark, sample.update_ms, sample.moving_ms
        );
        assert!(sample.lit.is_finite() && sample.lit > 0.01);
        assert!((0. ..sample.lit).contains(&sample.dark));
    }
    assert!((moved.lit - original.lit).abs() < 0.02 && (moved.lit - full.lit).abs() < 0.02);
    Ok(())
}
