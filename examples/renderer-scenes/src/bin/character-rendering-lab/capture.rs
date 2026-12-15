use super::{Options, PipelineResult, SceneRenderer, Shot, Studio, draw};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};

#[derive(Serialize, Deserialize)]
pub(super) struct Recipe {
    pub shot: Shot,
    pub extent: [u32; 2],
    pub api: String,
    pub technique: String,
    pub shadows: bool,
    pub lamp: bool,
    validation: bool,
}

fn displayed(x: f32) -> u8 {
    let x = (x - 0.004).max(0.);
    (255. * x * (6.2 * x + 0.5) / (x * (6.2 * x + 1.7) + 0.06)).round() as u8
}

fn save(opts: &Options, shot: &Shot, hdr: &[u8]) -> PipelineResult<()> {
    if shot.name.is_empty()
        || !shot
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("invalid capture name".into());
    }
    let path = opts.output.join(&shot.name);
    let [w, h] = opts.extent;
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for pixel in hdr.as_chunks::<8>().0 {
        for &component in pixel[..6].as_chunks::<2>().0 {
            let x = half::f16::from_le_bytes(component).to_f32();
            if !x.is_finite() {
                return Err("non-finite character output".into());
            }
            rgb.push(displayed(x));
        }
    }
    if hdr.len() != (w * h * 8) as usize || rgb.iter().all(|&x| x == rgb[0]) {
        return Err("unexpected or empty capture".into());
    }
    let output = std::io::BufWriter::new(std::fs::File::create(path.with_extension("png"))?);
    let mut encoder = png::Encoder::new(output, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    std::fs::write(path.with_extension("rgba16f"), hdr)?;
    let settings = Recipe {
        shot: shot.clone(),
        extent: opts.extent,
        api: opts.api.clone(),
        technique: opts.technique_name().into(),
        shadows: opts.shadows,
        lamp: !opts.lights.is_empty(),
        validation: cfg!(feature = "development-validation"),
    };
    std::fs::write(
        path.with_extension("json"),
        serde_json::to_vec_pretty(&settings)?,
    )?;
    Ok(())
}

pub(super) fn run(
    opts: &Options,
    renderer: &mut SceneRenderer,
    scene: &Studio,
) -> PipelineResult<()> {
    if let super::Mode::Replay(shot) = &opts.mode {
        save(opts, shot, &draw(renderer, scene, shot, opts)?)?;
    } else if matches!(opts.mode, super::Mode::Preview) {
        let mut out = std::io::stdout().lock();
        for line in std::io::stdin().lock().lines() {
            let shot: Shot = serde_json::from_str(&line?)?;
            let hdr = draw(renderer, scene, &shot, opts)?;
            if !shot.name.is_empty() {
                save(opts, &shot, &hdr)?;
            }
            out.write_all(&hdr)?;
            out.flush()?;
        }
    } else {
        let mut count = 0;
        for shot in &scene.manifest.shots {
            if shot.name.starts_with(&opts.filter) {
                let mut shot = shot.clone();
                shot.variant = opts.variant;
                shot.masked = !opts.blended;
                let data = draw(renderer, scene, &shot, opts)?;
                save(opts, &shot, &data)?;
                eprintln!("captured {}", shot.name);
                count += 1;
            }
        }
        if count == 0 {
            return Err("no matching shots".into());
        }
    }
    Ok(())
}
