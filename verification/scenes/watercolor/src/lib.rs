//! Procedural Watercolor Lab. Shader bytes come from the host at setup.
#![cfg(any(
    all(
        not(target_arch = "wasm32"),
        any(feature = "vulkan", all(windows, feature = "d3d12"))
    ),
    all(target_arch = "wasm32", target_os = "unknown", feature = "webgpu")
))]

mod artist;
#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
mod config;
mod control;
#[cfg(not(target_arch = "wasm32"))]
mod measure;
#[cfg(feature = "pbr-compare")]
mod reference;
mod settings;
mod still;
mod studio;
#[cfg(all(windows, feature = "presentation"))]
mod window;

#[cfg(not(target_arch = "wasm32"))]
use crate::{
    config::{Mode, Options, State, USAGE},
    studio::Studio,
};
use sashiko_renderer::{
    PipelineResult,
    core::runtime::{FrameCompletion, FrameId, Runtime},
};
#[cfg(not(target_arch = "wasm32"))]
use std::{path::Path, time::Duration};

#[cfg(not(target_arch = "wasm32"))]
const TIMEOUT: Duration = Duration::from_secs(30);

async fn completed(rt: &mut Runtime, id: FrameId) -> PipelineResult<FrameCompletion> {
    #[cfg(target_arch = "wasm32")]
    let completion = rt.wait_for_webgpu_frame(id).await?;
    #[cfg(not(target_arch = "wasm32"))]
    let completion = rt
        .wait_for_frame(id, TIMEOUT)?
        .ok_or("GPU frame timed out")?;
    Ok(completion)
}

async fn wait(rt: &mut Runtime, id: FrameId) -> PipelineResult<()> {
    drop(completed(rt, id).await?);
    Ok(())
}

fn encode_png(out: impl std::io::Write, [w, h]: [u32; 2], pixels: &[u8]) -> PipelineResult<()> {
    let mut encoder = png::Encoder::new(out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn save(path: &Path, size: [u32; 2], pixels: &[u8]) -> PipelineResult<()> {
    encode_png(
        std::io::BufWriter::new(std::fs::File::create(path)?),
        size,
        pixels,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn capture(opts: &Options, path: &Path, mut state: State) -> PipelineResult<()> {
    let mut studio = Studio::new(opts)?;
    let mut pixels = vec![0; opts.size[0] as usize * opts.size[1] as usize * 4];
    let result = (|| -> PipelineResult<()> {
        drop(studio.draw(state, Some(&mut pixels))?);
        save(path, opts.size, &pixels)?;
        println!("saved {}", path.display());
        if opts.compare {
            state.pbr = true;
            drop(studio.draw(state, Some(&mut pixels))?);
            let mut name = path
                .file_stem()
                .ok_or("expected a PNG file path")?
                .to_os_string();
            name.push("-pbr.png");
            let sibling = path.with_file_name(name);
            save(&sibling, opts.size, &pixels)?;
            println!("saved {}", sibling.display());
        }
        Ok(())
    })();
    studio.finish()?;
    result
}

#[cfg(not(target_arch = "wasm32"))]
fn sequence(opts: &Options, dir: &Path) -> PipelineResult<()> {
    std::fs::create_dir_all(dir)?;
    let path = |i: usize| dir.join(format!("frame-{i:03}.png"));
    if (0..240).any(|i| path(i).exists()) {
        return Err("choose a directory without existing sequence frames".into());
    }
    let mut studio = Studio::new(opts)?;
    let mut pixels = vec![0; opts.size[0] as usize * opts.size[1] as usize * 4];
    let result = (|| -> PipelineResult<()> {
        for i in 0..240 {
            let mut state = opts.state;
            state.time = (state.time + i as f32 / 60.) % 4.;
            if opts.tour {
                let phase = std::f32::consts::TAU * i as f32 / 240.;
                state.orbit[0] += 0.128 * phase.sin();
                state.orbit[1] += 0.035 * (1. - phase.cos());
                state.orbit[2] *= 1. - 0.017 * (1. - phase.cos());
            }
            drop(studio.draw(state, Some(&mut pixels))?);
            save(&path(i), opts.size, &pixels)?;
        }
        println!("240 frames at 60 Hz saved in {}", dir.display());
        Ok(())
    })();
    studio.finish()?;
    result
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> PipelineResult<()> {
    let mut args = std::env::args().skip(1);
    let Some(backend) = args.next() else {
        println!("{USAGE}");
        return Ok(());
    };
    match backend.as_str() {
        "--help" | "-h" => {
            println!("{USAGE}");
            return Ok(());
        }
        "--write-control" => {
            let path = args.next().ok_or("expected control output path")?;
            if args.next().is_some() {
                return Err("unexpected control output argument".into());
            }
            return control::Map::petals().save(Path::new(&path));
        }
        _ => {}
    }
    let opts = Options::parse(&backend, args)?;
    match &opts.mode {
        Mode::Capture(path) => capture(&opts, path, opts.state),
        Mode::Sequence(dir) => sequence(&opts, dir),
        Mode::Measure(count) => measure::run(&opts, *count),
        #[cfg(all(windows, feature = "presentation"))]
        Mode::Window => window::run(opts),
        #[cfg(not(all(windows, feature = "presentation")))]
        Mode::Window => {
            let _ = (opts.snapshots, opts.smoke);
            Err("the lab window requires Windows and --features presentation".into())
        }
    }
}
