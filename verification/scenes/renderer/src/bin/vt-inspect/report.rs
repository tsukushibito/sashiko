//! Diagnostics are written after the measured loop. Timings include the
//! completion of one headless view and submitted feedback work. PNG output
//! and coverage analysis never contribute to the reported frame times.
use super::{Args, FEEDBACK, FEEDBACK_BYTES, SCREEN, residency::Bindings, workload::Workload};
use sashiko_asset::vt::Residency;
use sashiko_asset_renderer::vt::{Coverage, DebugView};
use sashiko_renderer::{
    PipelineResult,
    passes::vt::{FeedbackRaster, FeedbackSample},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{fs::File, io::BufWriter, path::Path, time::Duration};

pub struct Trace {
    pixels: Vec<u8>,
    counts: Vec<u32>,
    charts: usize,
}
impl Trace {
    pub fn new(opts: &Args, charts: usize) -> Self {
        Self {
            pixels: vec![0; opts.frames * FEEDBACK_BYTES],
            counts: vec![0; (opts.frames + 1) * charts],
            charts,
        }
    }
    pub fn previous(&self, frame: usize) -> &[u32] {
        &self.counts[frame * self.charts..][..self.charts]
    }
    pub fn measure(
        &mut self,
        frame: usize,
        maps: &Bindings,
        feedback: Option<&FeedbackRaster>,
        mut capture: Option<&mut Capture>,
    ) -> PipelineResult<Coverage> {
        let pixels = &mut self.pixels[frame * FEEDBACK_BYTES..][..FEEDBACK_BYTES];
        if let Some(stream) = &maps.stream {
            let feedback = feedback.ok_or("missing feedback")?;
            pixels.copy_from_slice(feedback.pixels());
            if let Some(still) = &mut capture {
                for ((view, _), image) in DIAGNOSTICS.into_iter().zip(&mut still.diagnostics) {
                    stream.inspect(pixels, Some((view, image)))?;
                }
            }
            let result = stream.inspect(
                pixels,
                capture.map(|c| (DebugView::Fallback, c.overlay.as_mut_slice())),
            )?;
            for sample in feedback.samples() {
                self.counts[(frame + 1) * self.charts + usize::from(sample.owner) - 1] += 1;
            }
            Ok(result)
        } else {
            Ok(ordinary(
                pixels,
                &maps.levels,
                capture.map(|c| c.overlay.as_mut_slice()),
            ))
        }
    }
}

fn ordinary(pixels: &[u8], levels: &[u8], mut overlay: Option<&mut [u8]>) -> Coverage {
    let mut result = Coverage::default();
    for (i, &pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let Some(sample) = FeedbackSample::decode(pixel) else {
            continue;
        };
        let finest = levels[usize::from(sample.owner) - 1];
        let exact = finest <= sample.mip;
        result.requested += 1;
        result.exact += u64::from(exact);
        result.demand[sample.mip as usize] += 1;
        result.supplied[finest.max(sample.mip) as usize] += 1;
        if let Some(output) = &mut overlay {
            let color = if exact {
                [42, 198, 157, 255]
            } else {
                [252, 182, 62, 255]
            };
            output[4 * i..][..4].copy_from_slice(&color);
        }
    }
    result
}

#[derive(Default, Serialize)]
struct Row {
    frame: usize,
    captured: bool,
    us: f64,
    samples: u64,
    exact: u64,
    bytes: u64,
    resident_slots: usize,
    pending_reads: usize,
    waiting_for_copy: usize,
    published: u64,
    uploads: u64,
    evictions: u64,
    demand: [u64; 16],
    supplied: [u64; 16],
}

const DIAGNOSTICS: [(DebugView, &str); 3] = [
    (DebugView::RequestedMip, "requested"),
    (DebugView::SuppliedMip, "supplied"),
    (DebugView::Residency, "residency"),
];

pub struct Capture {
    frame: usize,
    pub hdr: Vec<u8>,
    overlay: Vec<u8>,
    diagnostics: Vec<Vec<u8>>,
}
pub struct Results {
    frames: Vec<Row>,
    captures: Vec<Capture>,
    #[cfg(feature = "memory-profiling")]
    pub memory: sashiko_renderer::core::measurement::Snapshot,
}
impl Results {
    pub fn new(opts: &Args, mode: Residency) -> Self {
        let captures = if opts.capture {
            [opts.frames / 2 - 1, opts.frames / 2, opts.frames - 1]
                .map(|frame| Capture {
                    frame,
                    hdr: vec![0; (SCREEN[0] * SCREEN[1] * 8) as usize],
                    overlay: vec![0; FEEDBACK_BYTES],
                    diagnostics: if mode == Residency::Virtual {
                        vec![vec![0; FEEDBACK_BYTES]; DIAGNOSTICS.len()]
                    } else {
                        Vec::new()
                    },
                })
                .into()
        } else {
            Vec::new()
        };
        Self {
            frames: Vec::with_capacity(opts.frames),
            captures,
            #[cfg(feature = "memory-profiling")]
            memory: Default::default(),
        }
    }
    pub fn capture(&mut self, frame: usize) -> Option<&mut Capture> {
        self.captures.iter_mut().find(|c| c.frame == frame)
    }
    pub fn record(
        &mut self,
        maps: &Bindings,
        elapsed: Duration,
        coverage: Coverage,
    ) -> PipelineResult<()> {
        if coverage.requested == 0 {
            return Err("empty feedback image".into());
        }
        let frame = self.frames.len();
        let mut row = Row {
            frame,
            captured: self.captures.iter().any(|c| c.frame == frame),
            us: elapsed.as_secs_f64() * 1e6,
            samples: coverage.requested,
            exact: coverage.exact,
            bytes: maps.transferred,
            demand: coverage.demand,
            supplied: coverage.supplied,
            ..Default::default()
        };
        if let Some(stream) = &maps.stream {
            let stats = stream.stats();
            if stats.failed != 0 {
                return Err("tile read failure".into());
            }
            row.uploads = stats.uploaded;
            row.evictions = stats.evicted;
            let usage = stream.usage();
            row.resident_slots = usage.resident;
            row.pending_reads = usage.pending_reads;
            row.waiting_for_copy = usage.waiting_for_copy;
            row.published = stats.published;
        }
        self.frames.push(row);
        Ok(())
    }

    pub fn finish(self, opts: &Args, mode: Residency, bytes: u64) -> PipelineResult<Value> {
        let turn = opts.frames / 2;
        let frames = &self.frames;
        let recovery = recover(&frames[turn..]);
        let last = frames.last().unwrap();
        let mut times = frames
            .iter()
            .filter(|r| !r.captured)
            .map(|r| r.us)
            .collect::<Vec<_>>();
        times.sort_unstable_by(f64::total_cmp);
        let feedback = if mode == Residency::Virtual {
            super::FEEDBACK_RESERVE
        } else {
            0
        };
        let mut prior = 0;
        for row in frames {
            if row.bytes - prior > opts.transfer {
                return Err("per-frame transfer budget exceeded".into());
            }
            prior = row.bytes;
        }
        if bytes + feedback > opts.budget {
            return Err("texture budget exceeded".into());
        }
        let summary = json!({
            "mean_target_pct":coverage(frames),"settled_pct":coverage(&frames[frames.len()*9/10..]),
            "before_turn_pct":coverage(&frames[turn-1..turn]),"at_turn_pct":coverage(&frames[turn..=turn]),
            "recovery_95":recovery,"median_ms":times[times.len()/2]/1000.,
            "p99_ms":times[(99*times.len()).div_ceil(100)-1]/1000.,
            "image_bytes":bytes,"feedback_bytes":feedback,"transfer_bytes":last.bytes,
            "uploads":last.uploads,"evictions":last.evictions,
        });
        #[cfg(feature = "memory-profiling")]
        let allocations = json!({
            "rust_calls":self.memory.rust.map(|v|v.calls),"native_events":self.memory.native,
            "vma_host_calls":self.memory.vma_host.map(|v|v.calls),"overflow":self.memory.overflowed,
        });
        #[cfg(not(feature = "memory-profiling"))]
        let allocations = Value::Null;
        for capture in self.captures {
            let stem = opts.output.join(format!("{mode:?}-{}", capture.frame));
            write_png(
                &stem.with_extension("png"),
                SCREEN,
                &tonemap(&capture.hdr, opts.scene == "bistro"),
            )?;
            write_png(
                &stem.with_extension("coverage.png"),
                FEEDBACK,
                &capture.overlay,
            )?;
            for ((_, name), image) in DIAGNOSTICS.into_iter().zip(capture.diagnostics) {
                write_png(
                    &stem.with_extension(format!("{name}.png")),
                    FEEDBACK,
                    &image,
                )?;
            }
        }
        Ok(json!({"mode":mode,"summary":summary,"allocations":allocations,"frames":frames}))
    }
}

fn coverage(rows: &[Row]) -> f64 {
    let (exact, total) = rows
        .iter()
        .fold((0, 0), |(a, b), r| (a + r.exact, b + r.samples));
    100. * exact as f64 / total as f64
}

// Require three consecutive views to avoid reporting a transient spike.
// Zero means the first view after the turn already met the threshold.
fn recover(rows: &[Row]) -> Option<Value> {
    let n = rows.windows(3).position(|window| {
        window
            .iter()
            .all(|r| r.samples > 0 && r.exact * 100 >= r.samples * 95)
    })?;
    let us = rows[..n].iter().fold(0., |sum, r| sum + r.us);
    Some(json!({"frames":n,"ms":us/1000.}))
}

fn tonemap(hdr: &[u8], lightmap: bool) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(hdr.len() / 2);
    for px in hdr.as_chunks::<8>().0 {
        for c in px[..6].as_chunks::<2>().0 {
            let x = exr::prelude::f16::from_le_bytes(*c).to_f32().max(0.)
                * if lightmap { 0.00055 } else { 1.6 };
            pixels.push((255. * (x / (1. + x)).powf(1. / 2.2)).round() as u8);
        }
        pixels.push(255);
    }
    pixels
}
fn write_png(path: &Path, [w, h]: [u32; 2], pixels: &[u8]) -> PipelineResult<()> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), w, h);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}
pub fn save(opts: &Args, scene: &Workload, results: Vec<Value>) -> PipelineResult<()> {
    let assets=scene.assets.iter().map(|a|json!({
        "sha256":a.digest,"size":a.layout().pixels(),"slots":a.slots,"first_mip":a.first,"pinned_mip":a.layout().root().mip
    })).collect::<Vec<_>>();
    let data = json!({
        "scene":opts.scene,"backend":opts.backend,"screen":SCREEN,"feedback":FEEDBACK,"turn":opts.frames/2,
        "separate_charts":opts.separate,"placements":scene.placements,"draws":scene.pieces.len(),"assets":assets,
        "budget":opts.budget,"transfer_limit":opts.transfer,"results":results,
        "repeats":opts.repeats,"capture":opts.capture,"validation":cfg!(feature="development-validation"),
    });
    std::fs::write(opts.output.join("results.json"), serde_json::to_vec(&data)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_requires_three_consecutive_visible_frames() {
        let rows = [96, 90, 95, 95, 95].map(|exact| Row {
            samples: 100,
            exact,
            us: 2000.,
            ..Default::default()
        });
        assert_eq!(recover(&rows), Some(json!({"frames":2,"ms":4.0})));
        assert_eq!(recover(&rows[..4]), None);
        assert_eq!(recover(&rows[2..]), Some(json!({"frames":0,"ms":0.0})));
    }
    #[test]
    fn ordinary_uses_each_charts_own_mip_and_excludes_background() {
        let image =
            [0u32, 1 << 20, (2 << 20) | (2 << 16), (2 << 20) | (1 << 16)].map(u32::to_le_bytes);
        let result = ordinary(image.as_flattened(), &[0, 2], None);
        assert_eq!((result.requested, result.exact), (3, 2));
    }
}
