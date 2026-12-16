use super::{
    RuntimeConfig, Technique,
    setup::{self, Display},
};
use sashiko_asset::scene::SceneLoad;
use std::{ffi::OsString, path::Path, time::Duration};

pub(super) fn capture(
    api: RuntimeConfig,
    package: &Path,
    view: &str,
    extent: [u32; 2],
    output: &Path,
    technique: Technique,
    rest: &[OsString],
) -> sashiko_renderer::pipeline::PipelineResult<()> {
    if rest.len() > 2 {
        return Err("expected optional frame count and display recipe".into());
    }
    let samples = rest
        .first()
        .map(|s| s.to_str().unwrap_or("").parse::<usize>())
        .transpose()?
        .unwrap_or(0);
    let display = match rest.get(1) {
        Some(recipe) => Display::Game(Some(Path::new(recipe))),
        None => Display::Reference,
    };
    let load = SceneLoad::open(package, view, extent)?;
    let (mut scene, mut renderer) = setup::headless(api, package, load, display, Some(technique))?;
    let pose = scene.named_view();
    scene.select_lods(&pose, extent[1]);
    let mut bytes = vec![0; (extent[0] as usize) * (extent[1] as usize) * 8];
    renderer.set_capture_profiling(samples != 0)?;
    let warmup = if samples == 0 { 1 } else { 5 };
    let mut gpu_us = Vec::with_capacity(samples);
    for index in 0..warmup + samples {
        let mut frame = renderer.begin_linear_frame()?;
        setup::draw(&scene, &mut frame)?;
        let ticket = frame.capture_linear()?;
        if !renderer.read_capture(&ticket, &mut bytes, Duration::from_secs(90))? {
            return Err("capture timeout".into());
        }
        if index >= warmup {
            let Some(sashiko_renderer::core::profiling::GpuTiming::Available { elapsed, .. }) =
                renderer.last_capture_metrics().map(|m| m.gpu)
            else {
                return Err("GPU timestamp unavailable".into());
            };
            gpu_us.push(elapsed.as_secs_f64() * 1e6);
        }
    }
    println!("{}", serde_json::json!({"graph_gpu_us":gpu_us}));
    std::fs::write(output, bytes)?;
    setup::finish(scene, renderer.into_runtime()?)
}
