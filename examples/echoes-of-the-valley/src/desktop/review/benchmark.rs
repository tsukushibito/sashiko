//! Replay a single-world review path without capture copies or file encoding.
use super::*;

#[derive(Clone, Copy)]
pub(in crate::desktop) enum Mode {
    Gpu { detail: bool },
    Present { vsync: bool },
}

struct Route {
    viewer: Viewer,
    profile: Option<gpu::Profile>,
    warmup: Option<Mode>,
    frames: usize,
    intervals: Vec<f64>,
    #[cfg(feature = "memory-profiling")]
    memory: Option<(Snapshot, Snapshot)>,
}

impl WindowGame<Controls3d> for Route {
    type Error = Box<dyn std::error::Error>;

    fn resize(&mut self, size: [u32; 2], retrying: bool) -> Result<()> {
        self.viewer.resize(size, retrying)
    }

    fn update(&mut self, input: &mut Controls3d, elapsed: Duration) -> Result<()> {
        let v = &mut self.viewer;
        if let Some(mode) = self.warmup {
            if v.changed.elapsed() > Duration::from_secs(55) {
                return Err("benchmark warmup timed out".into());
            }
            if v.ready >= 16 {
                if !v.renderer.wait_idle(Duration::from_secs(15))? {
                    return Err("warmup drain timed out".into());
                }
                if let Mode::Gpu { detail } = mode {
                    self.profile = Some(gpu::Profile::start(
                        &mut v.renderer,
                        v.request.shots.len(),
                        detail,
                    )?);
                }
                self.warmup = None;
            }
        }
        if self.warmup.is_none() {
            // The last shot may need several retries. Request exit only
            // after its presentation, when the host asks for a new pose.
            let Some(shot) = v.request.shots.front() else {
                input.quit = true;
                return Ok(());
            };
            v.pose = shot.viewpoint;
        }
        v.update(input, elapsed)
    }

    fn draw(&mut self) -> Result<Presentation> {
        if self.viewer.request.shots.is_empty() {
            // WindowHost checks quit at the beginning of its next step.
            return Ok(Presentation::Retry);
        }
        let outcome = self.viewer.draw()?;
        if self.warmup.is_none() {
            if matches!(outcome, Presentation::Retry) && self.profile.is_none() {
                if self.viewer.changed.elapsed() > Duration::from_secs(15) {
                    return Err("review presentation timed out".into());
                }
                return Ok(outcome);
            }
            if !matches!(outcome, Presentation::Presented(_)) {
                return Err("presentation interrupted during review measurement".into());
            }
            if let Some(p) = &mut self.profile {
                // Same isolated frame measurement as the game's --gpu-profile.
                if !self.viewer.renderer.wait_idle(Duration::from_secs(15))? {
                    return Err("GPU profile drain timed out".into());
                }
                p.poll(&mut self.viewer.renderer);
            }
            self.frames += 1;
            self.viewer.request.shots.pop_front();
            self.viewer.changed = Instant::now();
        }
        Ok(outcome)
    }

    fn presented(&mut self, interval: Duration) {
        self.viewer.presented(interval);
        if self.warmup.is_none() && self.profile.is_none() {
            // The first interval includes the warmup drain. Count only
            // intervals bounded by two measured presentations.
            if self.frames > 1 {
                self.intervals.push(interval.as_secs_f64() * 1000.);
            }
            #[cfg(feature = "memory-profiling")]
            {
                let now = Snapshot::now();
                self.memory.get_or_insert((now, now)).1 = now;
            }
        }
    }
}

pub(in crate::desktop) fn run(
    assets: &Path,
    request: Request,
    options: Options,
    mode: Mode,
) -> Result<()> {
    let count = request.shots.len();
    if count == 0 || request.candidate.is_some() || request.shots.iter().any(|s| s.after) {
        return Err("review measurements need a nonempty base-only shot sequence".into());
    }
    if matches!(mode, Mode::Present { .. }) && count < 2 {
        return Err("presentation timing needs at least two shots".into());
    }
    let host = WindowHost::open(
        "Sashiko review measurements",
        request.viewpoint.extent,
        Controls3d::default(),
        Duration::from_secs(20),
    )?;
    let mut viewer = Viewer::open(
        assets,
        request,
        options,
        host.window(),
        ViewerMode::Benchmark,
    )?;
    if matches!(mode, Mode::Present { vsync: false }) {
        viewer
            .renderer
            .set_present_mode(sashiko_renderer_pbr::core::PresentMode::Immediate)?;
    }
    viewer.pose = viewer.request.shots[0].viewpoint;
    let mut route = Route {
        viewer,
        profile: None,
        warmup: Some(mode),
        frames: 0,
        intervals: Vec::with_capacity(if matches!(mode, Mode::Present { .. }) {
            count - 1
        } else {
            0
        }),
        #[cfg(feature = "memory-profiling")]
        memory: None,
    };
    let result = host.run(&mut route, None, Duration::from_secs(60));
    route.viewer.close()?;
    result?;
    if route.frames != count {
        return Err("incomplete review measurement".into());
    }
    if let Some(profile) = route.profile {
        return profile.report(count);
    }
    if route.intervals.len() != count - 1 {
        return Err("missing presentation intervals".into());
    }
    #[cfg(feature = "memory-profiling")]
    if let Some((first, last)) = route.memory {
        let delta = last.since(first);
        println!(
            "review first..last presentation allocation_free={} {delta:?}",
            delta.is_allocation_free()
        );
    }
    report(&mut route.intervals);
    Ok(())
}
