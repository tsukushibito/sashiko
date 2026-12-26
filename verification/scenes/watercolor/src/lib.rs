//! A small native verification host. No shader binaries or artwork are embedded.
#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]

mod artist;
mod config;
mod control;
mod measure;
#[cfg(feature = "pbr-compare")]
mod reference;
mod still;
mod studio;
#[cfg(all(windows, feature = "presentation"))]
mod window;

use crate::{
    config::{Mode, Options, State, USAGE},
    studio::Studio,
};
use sashiko_renderer::{
    PipelineResult,
    core::runtime::{FrameId, Runtime},
};
use std::{path::Path, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(30);

fn wait(rt: &mut Runtime, id: FrameId) -> PipelineResult<()> {
    drop(
        rt.wait_for_frame(id, TIMEOUT)?
            .ok_or("GPU upload timed out")?,
    );
    Ok(())
}

fn save(path: &Path, [w, h]: [u32; 2], pixels: &[u8]) -> PipelineResult<()> {
    let mut encoder =
        png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}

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
