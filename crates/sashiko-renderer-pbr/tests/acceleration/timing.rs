//! Keep query overhead out of the unprofiled series. Both series validate
//! the same ray every frame and wait only at the existing readback boundary.
use super::*;
use sashiko_renderer_pbr::core::profiling::GpuTiming;

pub(super) struct Timings {
    warm: usize,
    samples: Vec<Sample>,
    profile_at: Option<usize>,
}

#[derive(Default)]
pub(super) struct Sample {
    pub record: Duration,
    compile: Duration,
    submit: Duration,
    wait: Duration,
    pub frame: Duration,
    phases: Option<[Duration; 5]>,
}

impl Timings {
    pub fn new() -> Self {
        let extended = std::env::var_os("SASHIKO_AS_BENCH").is_some();
        let (warm, count) = if extended { (128, 512) } else { (12, 64) };
        let series = warm + count;
        let total = if extended { 2 * series } else { series };
        Self {
            warm,
            samples: (0..total).map(|_| Sample::default()).collect(),
            profile_at: extended.then_some(series),
        }
    }

    pub fn iter(&mut self) -> impl Iterator<Item = (usize, bool, &mut Sample)> {
        let switch = self.profile_at;
        self.samples
            .iter_mut()
            .enumerate()
            .map(move |(i, s)| (i, Some(i) == switch, s))
    }

    pub fn report(&self, format: ShaderFormat, case: &str) {
        let series = self.profile_at.unwrap_or(self.samples.len());
        for (index, rows) in self.samples.chunks_exact(series).enumerate() {
            let mode = if index == 0 { "plain" } else { "profile" };
            let report = |name: &str, get: &dyn Fn(&Sample) -> Duration| {
                let mut values: Vec<_> = rows[self.warm..].iter().map(get).collect();
                values.sort_unstable();
                let p = |q: usize| values[(values.len() * q).div_ceil(100) - 1].as_secs_f64() * 1e6;
                println!(
                    "{format:?} {case} {mode} {name} p50/p95/p99 us {:.2}/{:.2}/{:.2}",
                    p(50),
                    p(95),
                    p(99)
                );
            };
            report("record", &|s| s.record);
            report("compile", &|s| s.compile);
            report("submit_accept", &|s| s.submit);
            report("wait_retire", &|s| s.wait);
            report("frame", &|s| s.frame);
            if index == 1 {
                for (i, name) in ["prepare", "native_record", "native_submit", "retire", "gpu"]
                    .iter()
                    .enumerate()
                {
                    report(name, &|s| s.phases.expect("missing submission metrics")[i]);
                }
            }
        }
    }
}

impl Sample {
    pub fn submit(
        &mut self,
        g: Graph,
        rt: &mut Runtime,
        manager: &mut AccelerationStructureManager,
    ) -> Result<(FrameSubmission, FrameCompletion)> {
        let start = Instant::now();
        let plan = g.compile()?;
        self.compile = start.elapsed();
        let start = Instant::now();
        let receipt = rt.submit(&plan)?;
        drop(plan);
        manager.accept(&receipt)?;
        self.submit = start.elapsed();
        let start = Instant::now();
        let mut end = rt
            .wait_for_frame(receipt.id(), TIMEOUT)?
            .ok_or("AS timeout")?;
        self.wait = start.elapsed();
        if let Some(m) = end.metrics() {
            let GpuTiming::Available { elapsed, .. } = m.gpu else {
                return Err("missing AS timestamps".into());
            };
            self.phases = Some([
                m.cpu_prepare,
                m.cpu_record,
                m.cpu_submit,
                m.cpu_retire,
                elapsed,
            ]);
        }
        manager.retire(&mut end)?;
        Ok((receipt, end))
    }
}
