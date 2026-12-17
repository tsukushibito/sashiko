//! Render waveform bins and optional 24-bit export with the live graph's mix settings.
use crate::{Result, protocol::Source};
use sashiko_audio::{AudioConfig, AudioController, MixGraph, MixSnapshot, RATE};
use serde_json::{Value, json};
use std::path::Path;

fn writer(path: &Path, out: &Path) -> Result<hound::WavWriter<std::io::BufWriter<std::fs::File>>> {
    if !out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        || out.exists() && path.canonicalize()? == out.canonicalize()?
    {
        return Err("export to a separate WAV file".into());
    }
    Ok(hound::WavWriter::create(
        out,
        hound::WavSpec {
            channels: 2,
            sample_rate: RATE,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        },
    )?)
}

pub fn render(
    graph: &MixGraph,
    levels: &MixSnapshot,
    source: Source,
    out: Option<&Path>,
) -> Result<Value> {
    let (clip, play) = source.prepare(true)?;
    let frames = clip.frames();
    let frame_rate = clip.sample_rate();
    let (mut controller, mut renderer) = AudioController::with_mix(
        AudioConfig {
            memory_bytes: usize::MAX,
            ..Default::default()
        },
        graph,
    )?;
    controller.snapshot(levels, 0)?;
    let clip = controller.register(clip)?;
    controller.play(clip, play)?;
    let total =
        (frames as f64 * RATE as f64 / (frame_rate as f64 * play.speed as f64)).ceil() as u64;
    let mut writer = out.map(|path| writer(&source.path, path)).transpose()?;
    let mut wave = [0f32; 1024];
    let mut buf = [[0.; 2]; 512];
    let start = std::time::Instant::now();
    for offset in (0..total).step_by(buf.len()) {
        let n = (total - offset).min(buf.len() as u64) as usize;
        renderer.render(&mut buf[..n]);
        for (i, pair) in buf[..n].iter().enumerate() {
            let index = ((offset + i as u64) * 1024 / total) as usize;
            for x in pair {
                wave[index] = wave[index].max(x.abs());
                if let Some(w) = writer.as_mut() {
                    w.write_sample((x * 8388607.) as i32)?
                }
            }
        }
    }
    if let Some(w) = writer {
        w.finalize()?
    }
    Ok(json!({
        "frames": frames, "samples": total, "wave": &wave[..],
        "elapsed_ms": start.elapsed().as_millis()
    }))
}
