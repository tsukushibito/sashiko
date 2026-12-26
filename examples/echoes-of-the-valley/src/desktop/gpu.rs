//! Explicit, fixed-length benchmark. Allocate before sampling, format after retirement.
use super::{Result, WindowRenderer};
use sashiko::profiling::WindowTimings;
use sashiko_renderer_pbr::core::profiling::{GpuTiming, PassProfiler};
use serde_json::json;

pub(super) struct Profile {
    timings: WindowTimings,
    passes: Option<PassProfiler>,
}

fn ns(time: GpuTiming) -> Result<u128> {
    match time {
        GpuTiming::Available { elapsed, .. } => Ok(elapsed.as_nanos()),
        _ => Err(format!("unavailable GPU timestamp: {time:?}").into()),
    }
}

impl Profile {
    pub(super) fn start(renderer: &mut WindowRenderer, count: usize, detail: bool) -> Result<Self> {
        let passes = detail
            .then(|| renderer.create_pass_profiler(count))
            .transpose()?;
        if let Some(p) = &passes {
            renderer.set_pass_profiler(Some(p.clone()))?;
        }
        renderer.set_profiling(true)?;
        Ok(Self {
            timings: WindowTimings::new(count),
            passes,
        })
    }

    pub(super) fn poll(&mut self, renderer: &mut WindowRenderer) -> Option<GpuTiming> {
        self.timings.poll(renderer)
    }

    pub(super) fn report(self, count: usize) -> Result<()> {
        for (frame, (graph, present)) in self.timings.finish(count)?.enumerate() {
            let total = ns(graph.gpu)?;
            let cpu = (graph.cpu_prepare + graph.cpu_record + graph.cpu_submit + graph.cpu_retire)
                .as_nanos();
            println!("gpu_ns {total} draws {} cpu_ns {cpu}", graph.raster_draws);
            if let Some(collector) = &self.passes {
                let sample = collector.take().ok_or("missing graph pass timings")?;
                if sample.total() != graph.gpu {
                    return Err("graph timing order mismatch".into());
                }
                let passes = sample
                    .passes()
                    .map(|(name, time)| Ok((name, ns(time)?)))
                    .collect::<Result<Vec<_>>>()?;
                let record = json!({
                    "frame": frame,
                    "graph_id": sample.graph_id(),
                    "gpu_ns": total,
                    "draws": graph.raster_draws,
                    "present_ns": ns(present)?,
                    "tail_ns": ns(sample.tail())?,
                    "passes_ns": passes,
                    "prepare_ns": graph.cpu_prepare.as_nanos(),
                    "record_ns": graph.cpu_record.as_nanos(),
                    "submit_ns": graph.cpu_submit.as_nanos(),
                    "retire_ns": graph.cpu_retire.as_nanos(),
                });
                println!("gpu_detail {record}");
            }
        }
        if self.passes.is_some_and(|p| p.take().is_some()) {
            return Err("unexpected graph pass timings".into());
        }
        Ok(())
    }
}

/// Observe the same two presentation boundaries with and without tracing.
pub(super) struct CpuWindow {
    skip: usize,
    end: usize,
    samples: [Option<std::io::Result<[u64; 2]>>; 2],
}
impl CpuWindow {
    pub fn new(skip: usize, end: usize) -> Result<Self> {
        if skip >= end {
            return Err("CPU window needs at least one measured frame".into());
        }
        let mut window = Self {
            skip,
            end,
            samples: [None, None],
        };
        window.observe(0);
        Ok(window)
    }
    pub fn observe(&mut self, count: usize) {
        if count == self.skip || count == self.end {
            self.samples[usize::from(count == self.end)] = Some(sashiko::profiling::cpu_times());
        }
    }
    pub fn write(
        self,
        file: std::fs::File,
        frame_thread: sashiko::window::FrameThreadStatus,
        requested: &str,
        participants: usize,
    ) -> Result<()> {
        let [a, b] = self.samples;
        let [thread, process] = a.ok_or("missing CPU start")??;
        let [last, total] = b.ok_or("missing CPU end")??;
        serde_json::to_writer(
            file,
            &json!({
                "frames": self.end - self.skip,
                "thread_ns": last - thread,
                "process_ns": total - process,
                "frame_thread": frame_thread,
                "render_threads": {"requested": requested, "applied": participants},
            }),
        )?;
        Ok(())
    }
}
