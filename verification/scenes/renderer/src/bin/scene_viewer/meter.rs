use super::{
    MaterialLodMode, Technique, Viewer,
    setup::{self, Display},
};
use sashiko_asset_renderer::scene::SceneLoad;
use std::{ffi::OsString, path::Path, time::Duration};

#[path = "../shared/measure.rs"]
mod measure;

#[derive(serde::Serialize)]
struct Sample {
    mode: &'static str,
    draws: usize,
    full: usize,
    transitioning: usize,
    distant: usize,
    cpu_prepare_us: f64,
    cpu_record_us: f64,
    cpu_submit_us: f64,
    cpu_retire_us: f64,
}

pub(super) fn capture(
    viewer: Viewer,
    package: &Path,
    view: &str,
    extent: [u32; 2],
    output: &Path,
    technique: Technique,
    rest: &[OsString],
) -> sashiko_renderer_pbr::PipelineResult<()> {
    let (rest, cycle) = match rest {
        [args @ .., flag] if flag == "--lod-cycle" => (args, true),
        _ => (rest, false),
    };
    if rest.len() > 2 {
        return Err("expected optional frame count and display recipe".into());
    }
    let samples = rest
        .first()
        .map(|s| s.to_str().unwrap_or("").parse::<usize>())
        .transpose()?
        .unwrap_or(0);
    if cycle
        && (samples == 0
            || !samples.is_multiple_of(3)
            || viewer.material_lod != MaterialLodMode::Auto)
    {
        return Err(
            "--lod-cycle requires Auto mode and a positive multiple of three samples".into(),
        );
    }
    let display = match rest.get(1) {
        Some(recipe) => Display::Game(Some(Path::new(recipe))),
        None => Display::Reference,
    };
    let load = SceneLoad::open(package, view, extent)?;
    let camera = load.camera();
    let (mut scene, mut renderer) =
        setup::headless(viewer, package, load, display, Some(technique))?;
    let pose = scene.named_view();
    // Cycle output contains the last three linear captures in selection order.
    // Reserve all planes up front to keep readback and retirement in the interval.
    let planes = if cycle { 3 } else { 1 };
    let plane = extent[0] as usize * extent[1] as usize * 8;
    let mut bytes = vec![0; plane * planes];
    renderer.set_capture_profiling(samples != 0)?;
    // End on Auto before recording a cycle. Its successor sees the same
    // shadow history on the first measured frame as on later iterations.
    let warmup = if samples == 0 {
        1
    } else if cycle {
        6
    } else {
        5
    };
    let mut gpu_us = Vec::with_capacity(samples);
    let mut measured = Vec::with_capacity(samples);
    let mut counters = None;
    for index in 0..warmup + samples {
        if index == warmup {
            counters = Some(measure::Counters::start());
        }
        let slot = if index < warmup {
            index
        } else {
            index - warmup
        } % planes;
        let mode = if cycle {
            [
                MaterialLodMode::Full,
                MaterialLodMode::Distant,
                MaterialLodMode::Auto,
            ][slot]
        } else {
            viewer.material_lod
        };
        scene.set_material_lod(mode);
        scene.select_lods(&pose, &camera);
        let mut frame = renderer.begin_linear_frame()?;
        setup::draw(&scene, &mut frame)?;
        let ticket = frame.capture_linear()?;
        let pixels = &mut bytes[slot * plane..(slot + 1) * plane];
        if !renderer.read_capture(&ticket, pixels, Duration::from_secs(90))? {
            return Err("capture timeout".into());
        }
        if index >= warmup {
            let metrics = renderer
                .last_capture_metrics()
                .ok_or("capture metrics missing")?;
            let sashiko_renderer_pbr::core::profiling::GpuTiming::Available { elapsed, .. } =
                metrics.gpu
            else {
                return Err("GPU timestamp unavailable".into());
            };
            gpu_us.push(elapsed.as_secs_f64() * 1e6);
            let lod = scene.material_lod_stats();
            measured.push(Sample {
                mode: mode.as_str(),
                draws: metrics.raster_draws,
                full: lod.full,
                transitioning: lod.transitioning,
                distant: lod.distant,
                cpu_prepare_us: metrics.cpu_prepare.as_secs_f64() * 1e6,
                cpu_record_us: metrics.cpu_record.as_secs_f64() * 1e6,
                cpu_submit_us: metrics.cpu_submit.as_secs_f64() * 1e6,
                cpu_retire_us: metrics.cpu_retire.as_secs_f64() * 1e6,
            });
        }
    }
    let memory = counters.map(measure::Counters::finish);
    let device = if samples > 0 {
        Some(measure::device(renderer.runtime_info())?)
    } else {
        None
    };
    let lod = scene.material_lod_stats();
    println!(
        "{}",
        serde_json::json!({"graph_gpu_us":gpu_us,"samples":measured,
            "device":device,"memory":memory,"linear_planes":planes,
        "material_lod":{"full":lod.full,"transitioning":lod.transitioning,
        "distant":lod.distant,"streamed":lod.streamed}})
    );
    std::fs::write(output, bytes)?;
    setup::finish(scene, renderer.into_runtime()?)
}
