//! One deterministic animated graph, including skinning and the SDR encoder.
//! No readback, PNG work, swapchain or display synchronization in the sample.
use crate::{config::Options, studio::Studio};
use sashiko_renderer::{PipelineResult, core::profiling::GpuTiming};
use std::{io::Write, time::Instant};

pub fn run(opts: &Options, count: usize) -> PipelineResult<()> {
    let mut studio = Studio::new(opts)?;
    studio.runtime.set_profiling(true)?;
    let result = sample(opts, &mut studio, count);
    studio.finish()?;
    result
}

fn sample(opts: &Options, studio: &mut Studio, count: usize) -> PipelineResult<()> {
    let mut gpu = Vec::with_capacity(count);
    let mut host = Vec::with_capacity(count);
    let mut wall = Vec::with_capacity(count);
    let mut build = Vec::with_capacity(count);
    let mut draws = 0;
    let mut raw = Vec::with_capacity(count);
    for n in 0..opts.warmup + count {
        #[cfg(feature = "memory-profiling")]
        let before = sashiko_renderer::core::measurement::Snapshot::now();
        let start = Instant::now();
        let mut state = opts.state;
        state.time = (state.time + ((n % 240) as f32) / 60.) % 4.;
        let (sent, s) = studio.draw(state, None)?;
        drop(sent);
        studio.runtime.collect_released_images()?;
        let elapsed = start.elapsed();
        if n < opts.warmup {
            continue;
        }
        #[cfg(feature = "memory-profiling")]
        {
            let delta = sashiko_renderer::core::measurement::Snapshot::now().since(before);
            if !delta.is_allocation_free() {
                return Err(format!("unprepared frame {n}: {delta:?}").into());
            }
        }
        let m = s.metrics.ok_or("missing native profiling sample")?;
        draws = m.raster_draws;
        let GpuTiming::Available {
            elapsed: device, ..
        } = m.gpu
        else {
            return Err("GPU timestamp not available".into());
        };
        gpu.push(device);
        build.push(s.build);
        host.push(s.build + m.cpu_prepare + m.cpu_record + m.cpu_submit + m.cpu_retire);
        wall.push(elapsed);
        raw.push((s.wait, m));
    }
    // Write only after reclamation, so I/O never falls inside a sample.
    if let Some(path) = &opts.samples {
        let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
        writeln!(
            file,
            "frame,draws,build_ns,prepare_ns,record_ns,submit_ns,retire_ns,wait_call_ns,active_ns,gpu_ns,wall_ns"
        )?;
        for (index, (wait, m)) in raw.iter().enumerate() {
            writeln!(
                file,
                "{},{},{},{},{},{},{},{},{},{},{}",
                opts.warmup + index,
                m.raster_draws,
                build[index].as_nanos(),
                m.cpu_prepare.as_nanos(),
                m.cpu_record.as_nanos(),
                m.cpu_submit.as_nanos(),
                m.cpu_retire.as_nanos(),
                wait.as_nanos(),
                host[index].as_nanos(),
                gpu[index].as_nanos(),
                wall[index].as_nanos()
            )?;
        }
        file.flush()?;
    }
    println!(
        "{}x{} warmup={} frames={count} draws={draws} memory_checks={}",
        opts.size[0],
        opts.size[1],
        opts.warmup,
        cfg!(feature = "memory-profiling")
    );
    for (label, mut values) in [
        ("graph_build", build),
        ("cpu_active", host),
        ("graph_gpu", gpu),
        ("wait_inclusive", wall),
    ] {
        values.sort_unstable();
        let percentile = |n: usize| values[(n * count).div_ceil(100) - 1].as_secs_f64() * 1000.;
        println!(
            "{label} ms  p50={:0.3} p95={:0.3} p99={:0.3} max={:0.3}",
            percentile(50),
            percentile(95),
            percentile(99),
            percentile(100)
        );
    }
    Ok(())
}
