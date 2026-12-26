//! The measured work sums submission and collection of the same view.
//! Separate wall cadence includes inline diagnostics and any overlap. PNG
//! encoding runs only after measurement.
use super::{Args, residency::Bindings, workload::Workload};
use sashiko_asset::vt::Residency;
use sashiko_asset_renderer::vt::{Coverage, DebugView, FeedbackState};
use sashiko_renderer_pbr::{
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
    stride: usize,
}
impl Trace {
    pub fn new(opts: &Args, charts: usize, retain: bool) -> Self {
        Self {
            pixels: vec![
                0;
                if !retain {
                    opts.feedback_bytes()
                } else {
                    opts.frames * opts.feedback_bytes()
                }
            ],
            stride: opts.feedback_bytes(),
            counts: vec![0; (opts.frames + 1) * charts],
            charts,
        }
    }
    pub fn view(&self, frame: usize) -> &[u8] {
        &self.pixels[frame * self.stride..][..self.stride]
    }
    pub fn previous(&self, frame: usize) -> &[u32] {
        &self.counts[frame * self.charts..][..self.charts]
    }
    pub fn measure(
        &mut self,
        frame: usize,
        maps: &Bindings,
        feedback: Option<&FeedbackRaster>,
        saved: Option<&FeedbackState>,
        mut capture: Option<&mut Capture>,
    ) -> PipelineResult<Coverage> {
        let start = if self.pixels.len() == self.stride {
            0
        } else {
            frame * self.stride
        };
        let pixels = &mut self.pixels[start..][..self.stride];
        if let Some(stream) = &maps.stream {
            let feedback = feedback.ok_or("missing feedback")?;
            pixels.copy_from_slice(feedback.pixels());
            if let Some(still) = &mut capture {
                for ((view, _), image) in DIAGNOSTICS.into_iter().zip(&mut still.diagnostics) {
                    stream.inspect_at(saved, pixels, Some((view, image)))?;
                }
            }
            let result = stream.inspect_at(
                saved,
                pixels,
                capture.map(|c| (DebugView::Fallback, c.overlay.as_mut_slice())),
            )?;
            for sample in feedback.samples() {
                self.counts[(frame + 1) * self.charts + sample.owner as usize - 1] += 1;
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
    for (i, &pixel) in pixels
        .as_chunks::<{ FeedbackSample::BYTES }>()
        .0
        .iter()
        .enumerate()
    {
        let Some(sample) = FeedbackSample::decode(pixel) else {
            continue;
        };
        let finest = levels[sample.owner as usize - 1];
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
    cadence_us: f64,
    root_fallback: u64,
    dropped_votes: u64,
    directory_bytes: u64,
    deferred: u64,
    gpu_us: Option<f64>,
    submit_us: f64,
    feedback_us: f64,
    feedback_gpu_us: Option<f64>,
    opaque_gpu_us: Option<f64>,
    samples: u64,
    exact: u64,
    bytes: u64,
    resident_slots: usize,
    pending_reads: usize,
    waiting_for_copy: usize,
    published: u64,
    uploads: u64,
    worker_us: f64,
    evictions: u64,
    demand: [u64; 32],
    supplied: [u64; 32],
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
#[derive(Default)]
pub struct Timings {
    pub interval: Duration,
    pub cadence: Duration,
    pub gpu: Option<Duration>,
    pub submit: Duration,
    pub feedback: Duration,
}
#[derive(Default, Serialize)]
pub struct GraphTime {
    pub graph: u64,
    pub gpu_us: f64,
    pub feedback_us: f64,
    pub opaque_us: f64,
}
pub struct Results {
    transfer_gpu_us: Vec<f64>,
    frames: Vec<Row>,
    captures: Vec<Capture>,
    #[cfg(feature = "memory-profiling")]
    pub memory: sashiko_renderer_pbr::core::measurement::Snapshot,
}
impl Results {
    pub fn new(opts: &Args, mode: Residency) -> Self {
        let captures = if opts.capture {
            [opts.frames / 2 - 1, opts.frames / 2, opts.frames - 1]
                .map(|frame| Capture {
                    frame,
                    hdr: vec![0; (opts.screen[0] * opts.screen[1] * 8) as usize],
                    overlay: vec![0; opts.overlay_bytes()],
                    diagnostics: if mode == Residency::Virtual {
                        vec![vec![0; opts.overlay_bytes()]; DIAGNOSTICS.len()]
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
            transfer_gpu_us: Vec::new(),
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
        times: Timings,
        coverage: Coverage,
        saved: Option<&FeedbackState>,
    ) -> PipelineResult<()> {
        if coverage.requested == 0 {
            return Err("empty feedback image".into());
        }
        let frame = self.frames.len();
        let mut row = Row {
            frame,
            captured: self.captures.iter().any(|c| c.frame == frame),
            us: times.interval.as_secs_f64() * 1e6,
            gpu_us: times.gpu.map(|v| v.as_secs_f64() * 1e6),
            submit_us: times.submit.as_secs_f64() * 1e6,
            feedback_us: times.feedback.as_secs_f64() * 1e6,
            cadence_us: times.cadence.as_secs_f64() * 1e6,
            root_fallback: coverage.root_fallback,
            samples: coverage.requested,
            exact: coverage.exact,
            bytes: maps.transferred,
            demand: coverage.demand,
            supplied: coverage.supplied,
            ..Default::default()
        };
        if let Some(stream) = &maps.stream {
            let stats = saved.map_or_else(|| stream.stats(), FeedbackState::stats);
            row.bytes = stats.transfer_bytes;
            if stats.failed != 0 {
                return Err("tile read failure".into());
            }
            row.worker_us = stats.worker_time.as_secs_f64() * 1e6;
            row.uploads = stats.uploaded;
            row.evictions = stats.evicted;
            let usage = saved.map_or_else(|| stream.usage(), FeedbackState::usage);
            row.resident_slots = usage.resident;
            row.pending_reads = usage.pending_reads;
            row.waiting_for_copy = usage.waiting_for_copy;
            row.published = stats.published;
            row.dropped_votes = usage.dropped_votes;
            row.directory_bytes = stats.directory_bytes;
            row.deferred = stats.deferred;
        }
        self.frames.push(row);
        Ok(())
    }

    pub fn set_profiles(&mut self, ids: &[u64], graphs: &[GraphTime]) -> PipelineResult<()> {
        if graphs.is_empty() {
            return Ok(());
        }
        for graph in graphs {
            match ids.binary_search(&graph.graph) {
                Ok(n) => {
                    self.frames[n].feedback_gpu_us = Some(graph.feedback_us);
                    self.frames[n].opaque_gpu_us = Some(graph.opaque_us);
                }
                Err(_) if graph.graph >= ids[0] => self.transfer_gpu_us.push(graph.gpu_us),
                _ => (),
            }
        }
        if self
            .frames
            .iter()
            .any(|f| f.feedback_gpu_us.is_none() || f.gpu_us.is_none())
        {
            return Err("missing view timing".into());
        }
        Ok(())
    }
    pub fn finish(self, opts: &Args, mode: Residency, bytes: u64) -> PipelineResult<Value> {
        let turn = opts.frames / 2;
        let frames = &self.frames;
        let recovery = matches!(opts.route.as_str(), "tour" | "jump")
            .then(|| recover(&frames[turn..]))
            .flatten();
        let last = frames.last().unwrap();
        let mut times = frames
            .iter()
            .filter(|r| !r.captured)
            .map(|r| r.us)
            .collect::<Vec<_>>();
        times.sort_unstable_by(f64::total_cmp);
        let feedback = if mode == Residency::Virtual {
            opts.reserve()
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
            "p95_ms":times[(95*times.len()).div_ceil(100)-1]/1000., "max_ms":times.last().unwrap()/1000.,
            "p99_ms":times[(99*times.len()).div_ceil(100)-1]/1000.,
            "directory_bytes":last.directory_bytes,"dropped_votes":last.dropped_votes,"deferred":last.deferred,"image_bytes":bytes,"feedback_bytes":feedback,"transfer_bytes":last.bytes,
            "worker_us":last.worker_us,"uploads":last.uploads,"evictions":last.evictions,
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
                opts.screen,
                &tonemap(&capture.hdr, opts.scene == "bistro"),
            )?;
            write_png(
                &stem.with_extension("coverage.png"),
                opts.feedback(),
                &capture.overlay,
            )?;
            for ((_, name), image) in DIAGNOSTICS.into_iter().zip(capture.diagnostics) {
                write_png(
                    &stem.with_extension(format!("{name}.png")),
                    opts.feedback(),
                    &image,
                )?;
            }
        }
        Ok(
            json!({"mode":mode,"transfer_gpu_us":self.transfer_gpu_us,"summary":summary,"allocations":allocations,"frames":frames}),
        )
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
pub fn save(
    opts: &Args,
    scene: &Workload,
    results: Vec<Value>,
    reference: Option<&Trace>,
) -> PipelineResult<()> {
    let assets=scene.assets.iter().map(|a|json!({
        "page_side":a.layout().side(),"planes":a.layout().plane_count(),"virtual_pages":a.layout().page_count(),"sha256":a.digest,"size":a.layout().pixels(),"slots":a.slots,"first_mip":a.first,"pinned_mip":a.layout().root().mip
    })).collect::<Vec<_>>();
    let data = json!({
        "paced_60":opts.pace,
        "reference_grid":reference.map(|t|sashiko_asset::Digest::of(&t.pixels)),
        "queue":opts.queue,"prefetch_frames":opts.prefetch,"divisor":opts.divisor,"route":opts.route,"km":opts.km,"pipelined":opts.pipelined,"profile":opts.profile,"scene":opts.scene,"backend":opts.backend,"screen":opts.screen,"feedback":opts.feedback(),"turn":opts.frames/2,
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
            [0u64, 1 << 37, (2 << 37) | (2 << 32), (2 << 37) | (1 << 32)].map(u64::to_le_bytes);
        let result = ordinary(image.as_flattened(), &[0, 2], None);
        assert_eq!((result.requested, result.exact), (3, 2));
    }
}
