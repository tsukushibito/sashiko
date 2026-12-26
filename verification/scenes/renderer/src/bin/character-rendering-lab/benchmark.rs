//! Reuse the interactive scene with animated input, no readbacks or window.
use super::{Options, PipelineResult, SceneRenderer, Shot, Studio, Variant, WAIT, submit};
use sashiko_renderer_pbr::core::{profiling::GpuTiming, runtime::FrameId};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Instant};

#[path = "../shared/measure.rs"]
mod measure;

#[derive(Default, Serialize)]
struct Sample {
    cpu_ns: u64,
    gpu_ns: u64,
    interval_ns: Option<u64>,
    passes: usize,
    draws: usize,
    inline_upload_bytes: Option<usize>,
}

fn finish(renderer: &mut SceneRenderer, id: FrameId, sample: &mut Sample) -> PipelineResult<()> {
    let done = renderer
        .runtime()
        .wait_for_frame(id, WAIT)?
        .ok_or("measurement timeout")?;
    let m = done.metrics().ok_or("missing submission metrics")?;
    let GpuTiming::Available { elapsed, .. } = m.gpu else {
        return Err("missing GPU timestamp".into());
    };
    sample.cpu_ns += m.cpu_retire.as_nanos() as u64;
    sample.gpu_ns = elapsed.as_nanos() as u64;
    sample.draws = m.raster_draws;
    Ok(())
}

fn measure(
    options: &Options,
    renderer: &mut SceneRenderer,
    scene: &Studio,
    initial: &Shot,
    count: usize,
) -> PipelineResult<Value> {
    let mut samples = Vec::<Sample>::with_capacity(count);
    let mut pending = VecDeque::<(usize, FrameId)>::with_capacity(2);
    let mut current = initial.clone();
    let mut previous = None;
    let distance = initial.eye[2] - initial.target[2];
    let counters = measure::Counters::start();
    let start = Instant::now();
    for step in 0..count {
        if pending.len() == 2 {
            let (slot, id) = pending.pop_front().unwrap();
            finish(renderer, id, &mut samples[slot])?;
        }
        let cpu = Instant::now();
        let interval_ns = previous
            .replace(cpu)
            .map(|last| (cpu - last).as_nanos() as u64);
        let t = step as f32 * std::f32::consts::TAU / 240.;
        let angle = t.sin() * 0.095;
        current.eye[0] = initial.target[0] + angle.sin() * distance;
        current.eye[2] = initial.target[2] + angle.cos() * distance;
        current.light[0] = initial.light[0] + (t * 1.5).sin() * 0.22;
        current.pupil = 0.45 + 0.12 * (t * 0.5).sin();
        current.gaze = [11. * (t * 2.).sin(), 5. * (t * 3.).cos()];
        let submitted = submit(renderer, scene, &current, options)?;
        samples.push(Sample {
            cpu_ns: cpu.elapsed().as_nanos() as u64,
            passes: submitted.passes,
            interval_ns,
            inline_upload_bytes: submitted.uploads,
            ..Sample::default()
        });
        pending.push_back((step, submitted.id));
    }
    for (slot, id) in pending.drain(..) {
        finish(renderer, id, &mut samples[slot])?;
    }
    let wall = start.elapsed().as_nanos() as u64;
    let memory = counters.finish();
    Ok(json!({"wall_ns":wall,"memory":memory,"samples":samples}))
}

fn cases(scene: &Studio, opts: &Options) -> PipelineResult<Vec<(String, Shot)>> {
    let mut result = Vec::new();
    for (label, view, heads) in [
        ("close", "ira-front-key", 1),
        ("talk", "ira-talk-key", 1),
        ("group", "ira-talk-key", 3),
    ] {
        let s = scene
            .manifest
            .shots
            .iter()
            .find(|s| s.name == view)
            .ok_or("missing benchmark preset")?;
        for (mode, variant) in [
            ("pbr", Variant::Pbr),
            ("skin", Variant::Skin),
            ("extended", Variant::Extended),
            ("no-diffusion", Variant::Extended),
            ("no-sclera-diffusion", Variant::Extended),
            ("no-transmission", Variant::Extended),
            ("one-lobe", Variant::Extended),
            ("no-refraction", Variant::Extended),
            ("no-contact", Variant::Extended),
        ] {
            if label != "close" && (mode.starts_with("no-") || mode == "one-lobe") {
                continue;
            }
            let name = format!("{label}-{mode}");
            if !name.starts_with(&opts.filter) {
                continue;
            }
            let mut shot = s.clone();
            shot.variant = variant;
            shot.heads = heads;
            shot.masked = !opts.blended;
            match mode {
                "no-diffusion" => shot.diffusion = false,
                "no-sclera-diffusion" => shot.sclera_diffusion = false,
                "no-transmission" => shot.transmission = false,
                "one-lobe" => shot.dual_lobe = false,
                "no-refraction" => shot.refraction = false,
                "no-contact" => shot.contact = false,
                _ => {}
            }
            result.push((name, shot));
        }
    }
    if result.is_empty() {
        return Err("no matching benchmark cases".into());
    }
    Ok(result)
}

pub(super) fn run(
    opts: &Options,
    renderer: &mut SceneRenderer,
    scene: &Studio,
) -> PipelineResult<()> {
    let jobs = cases(scene, opts)?;
    renderer.runtime().set_profiling(true)?;
    let mut series = Vec::new();
    for run in 0..opts.repeats {
        for step in 0..jobs.len() {
            let (case, shot) = &jobs[(step + run * 5) % jobs.len()];
            if opts.warmup != 0 {
                measure(opts, renderer, scene, shot, opts.warmup)?;
            }
            let data = measure(opts, renderer, scene, shot, opts.frames)?;
            eprintln!(
                "run {} {case}  {:0.3} ms/frame",
                run + 1,
                data["wall_ns"].as_u64().unwrap() as f64 / 1e6 / opts.frames as f64
            );
            series.push(json!({"repeat":run+1,"case":case,"measurement":data}));
        }
    }
    let report = json!({"device":measure::device(renderer.runtime())?,"api":opts.api,"technique":opts.technique_name(),
        "extent":opts.extent,"warmup":opts.warmup,"frames":opts.frames,"repeats":opts.repeats,
        "local_lights":opts.lights.len(),"shadows":opts.shadows,"blended":opts.blended,
        "in_flight":2,"validation":cfg!(feature="development-validation"),"series":series});
    std::fs::write(
        opts.output.join("benchmark.json"),
        serde_json::to_vec(&report)?,
    )?;
    Ok(())
}
