use sashiko_asset::scene::DisplayScene;
use sashiko_renderer::core::{
    runtime::{RuntimeConfig, VulkanConfig},
    vulkan::ValidationMode,
};
use std::{path::Path, time::Duration};
fn main() -> sashiko_renderer::pipeline::PipelineResult<()> {
    let args: Vec<_> = std::env::args().collect();
    if !(8..=10).contains(&args.len()) {
        return Err("usage: diffuse-meter vulkan|d3d12 PACKAGE VIEW WIDTH HEIGHT OUTPUT.rgba16f forward|deferred [TIMED_FRAMES [DISPLAY_RECIPE.json]]".into());
    }
    let api = match args[1].as_str() {
        "vulkan" => RuntimeConfig::Vulkan(VulkanConfig {
            validation: ValidationMode::Disabled,
            ..Default::default()
        }),
        #[cfg(all(windows, feature = "d3d12"))]
        "d3d12" => RuntimeConfig::D3D12(Default::default()),
        _ => return Err("unknown API".into()),
    };
    let extent = [args[4].parse()?, args[5].parse()?];
    let technique = match args[7].as_str() {
        "forward" => sashiko_renderer::pipeline::Technique::Forward,
        "deferred" => sashiko_renderer::pipeline::Technique::Deferred,
        _ => return Err("unknown technique".into()),
    };
    let technique = renderer_scenes::capture_programs(Path::new(&args[2]), technique, api)?;
    let samples = args
        .get(8)
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(0);
    let (mut scene, mut renderer) = if let Some(recipe) = args.get(9) {
        DisplayScene::headless_display(
            Path::new(&args[2]),
            &args[3],
            extent,
            api,
            technique,
            Some(Path::new(recipe)),
        )?
    } else {
        DisplayScene::headless_with_programs(Path::new(&args[2]), &args[3], extent, api, technique)?
    };
    let pose = scene.settings.views[&args[3]];
    scene.select_lods(&pose, extent[1]);
    let mut bytes = vec![0; (extent[0] as usize) * (extent[1] as usize) * 8];
    renderer.set_capture_profiling(samples != 0)?;
    let warmup = if samples == 0 { 1 } else { 5 };
    let mut gpu_us = Vec::with_capacity(samples);
    for index in 0..warmup + samples {
        let mut frame = renderer.begin_frame()?;
        scene.draw(&mut frame)?;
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
    std::fs::write(&args[6], bytes)?;
    scene.release(&mut renderer.into_runtime()?)?;
    Ok(())
}
