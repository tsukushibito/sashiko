//! One owner for live GPU results. Only finish waits. All JSON is built after drain.
use super::{GpuTiming, PipelineResult, Value, WindowRenderer, json, performance_counter};
use sashiko_renderer_pbr::core::profiling::{Calibration, PassProfiler, trace};
use std::{
    io::{BufWriter, Write},
    path::Path,
    time::{Duration, Instant},
};

/// One fixed-length sequence on the current window thread, including warmup.
pub struct FrameProfiler {
    session: trace::Session,
    passes: PassProfiler,
    anchors: Vec<(Calibration, u64)>,
    start: i64,
    hz: i64,
    bound: u64,
    next: usize,
    previous: (bool, bool),
}
pub struct FrameReport {
    recording: trace::Recording,
    passes: PassProfiler,
    clock: Value,
}
impl FrameProfiler {
    /// Start at an idle boundary without another pass collector. This owns the
    /// profiling queues until finish. On cancellation, drain the renderer and
    /// detach the pass collector before reusing it.
    pub fn start(renderer: &mut WindowRenderer, frames: usize) -> PipelineResult<Self> {
        Self::start_with_split(renderer, frames, None)
    }

    /// Like [Self::start], optionally marking the first matching Vulkan
    /// pass after its leading barriers. This can affect GPU scheduling.
    pub fn start_with_split(
        renderer: &mut WindowRenderer,
        frames: usize,
        vulkan_pass: Option<&str>,
    ) -> PipelineResult<Self> {
        let origin = Instant::now();
        let (start, hz) = performance_counter()?;
        let bound = origin.elapsed().as_nanos() as u64;
        let session = trace::Session::start(frames, origin)?;
        let passes = renderer.create_pass_profiler_with_split(frames + 32, vulkan_pass)?;
        let previous = renderer.timing_enabled();
        renderer.set_pass_profiler(Some(passes.clone()))?;
        if let Err(error) = renderer.set_profiling(true) {
            renderer.set_pass_profiler(None)?;
            return Err(error);
        }
        let mut result = Self {
            session,
            passes,
            anchors: Vec::with_capacity(frames / 60 + 2),
            start,
            hz,
            bound,
            next: 60,
            previous,
        };
        result.sample(renderer);
        Ok(result)
    }
    fn sample(&mut self, renderer: &mut WindowRenderer) {
        let before = Instant::now();
        if let Some(pair) = renderer.runtime_info().calibration()
            && self.anchors.len() < self.anchors.capacity()
        {
            self.anchors
                .push((pair, before.elapsed().as_nanos() as u64));
        }
    }
    /// Call after each attempt. Feed this same retired sample to dynamic resolution.
    pub fn poll(&mut self, renderer: &mut WindowRenderer, completed: usize) -> Option<GpuTiming> {
        let mut timing = None;
        while let Some(m) = renderer.take_graph_profile() {
            timing = Some(m.gpu)
        }
        if completed >= self.next {
            self.sample(renderer);
            self.next = completed + 60;
        }
        timing
    }
    pub fn finish(mut self, renderer: &mut WindowRenderer) -> PipelineResult<FrameReport> {
        if !renderer.wait_idle(Duration::from_secs(15))? {
            return Err("profile drain timed out".into());
        }
        self.sample(renderer);
        while renderer.take_graph_profile().is_some() {}
        let recording = self.session.finish();
        renderer.set_pass_profiler(None)?;
        renderer.set_profiling(self.previous.1)?;
        renderer.set_graph_profiling(self.previous.0)?;
        if recording.overflow || recording.completed != recording.frames.len() {
            return Err("incomplete frame trace or storage exhausted".into());
        }
        let clock = json!({"origin_qpc":self.start,"frequency":self.hz,"origin_bound_ns":self.bound,
            "anchors":self.anchors.iter().map(|(c,b)|json!({"gpu":c.gpu,"qpc":c.qpc,"deviation_ns":c.deviation_ns,"call_ns":b})).collect::<Vec<_>>()});
        Ok(FrameReport {
            recording,
            passes: self.passes,
            clock,
        })
    }
}
fn gpu(t: GpuTiming) -> Value {
    match t {
        GpuTiming::Available {
            elapsed,
            ticks,
            timestamp_period_ns,
            valid_bits,
        } => {
            json!({"ns":elapsed.as_nanos(),"ticks":ticks,"period":timestamp_period_ns,"bits":valid_bits})
        }
        other => json!({"missing":format!("{other:?}")}),
    }
}
impl FrameReport {
    /// Write a header followed by one line per accepted presentation. Includes
    /// discarded draws with the same logical frame and their original IDs.
    pub fn write(self, path: &Path) -> PipelineResult<()> {
        let mut dst = BufWriter::new(std::fs::File::create_new(path)?);
        writeln!(
            dst,
            "{}",
            json!({"version":1,"clock":self.clock,"pid":std::process::id()})
        )?;
        let mut draws = self.recording.draws.into_iter().peekable();
        for (i, frame) in self.recording.frames.into_iter().enumerate() {
            let mut submissions = Vec::new();
            let mut accepted = 0;
            while draws.peek().is_some_and(|d| d.frame == i + 1) {
                let draw = draws.next().unwrap();
                let m = draw.metrics.ok_or("missing graph retirement")?;
                let p = self.passes.take().ok_or("missing pass sample")?;
                if p.graph_id() != draw.graph || p.total() != m.gpu {
                    return Err("graph identity mismatch".into());
                }
                if draw.outcome == "presented" {
                    accepted += 1;
                    if draw.presentation.is_none() {
                        return Err("missing presentation completion".into());
                    }
                }
                let present=draw.presentation.map(|a|json!({"gpu":gpu(a.gpu),"cpu_ns":{
                    "acquire":a.cpu_acquire.as_nanos(),"prepare":a.cpu_prepare.as_nanos(),"record":a.cpu_record.as_nanos(),
                    "submit":a.cpu_submit.as_nanos(),"present":a.cpu_present.as_nanos(),"retire":a.cpu_retire.as_nanos()}}));
                let mut submission = json!({"graph":draw.graph,"submission":draw.submission.serial(),"outcome":draw.outcome,
                    "gpu":gpu(m.gpu),"draws":m.raster_draws,"present":present,"cpu_ns":{"prepare":m.cpu_prepare.as_nanos(),
                    "record":m.cpu_record.as_nanos(),"submit":m.cpu_submit.as_nanos(),"retire":m.cpu_retire.as_nanos()},
                    "passes":p.passes().map(|(name,t)|(name,gpu(t))).collect::<Vec<_>>(),"tail":gpu(p.tail())});
                if let Some(split) = p.split() {
                    submission["pass_split"] = json!({
                        "index": split.index,
                        "before_commands": gpu(split.before_commands),
                        "commands": gpu(split.commands),
                    });
                }
                submissions.push(submission);
            }
            if accepted != 1 {
                return Err("expected one accepted presentation per frame".into());
            }
            let spans = frame
                .spans
                .iter()
                .map(|p| {
                    (
                        p.name.to_owned(),
                        json!({"start":p.start,"end":p.end,"ns":p.elapsed,"calls":p.calls}),
                    )
                })
                .collect::<serde_json::Map<_, _>>();
            writeln!(
                dst,
                "{}",
                json!({"frame":i+1,"start":frame.start,"end":frame.end,"spans":spans,
                "counters":frame.counters.into_iter().collect::<std::collections::BTreeMap<_,_>>(),"submissions":submissions})
            )?;
        }
        if draws.next().is_some() || self.passes.take().is_some() {
            return Err("extra GPU results".into());
        }
        dst.flush()?;
        Ok(())
    }
}
