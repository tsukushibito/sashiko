//! Replay a single-world review path without capture copies or file encoding.
use super::*;

struct Route {
    viewer: Viewer,
    profile: Option<gpu::Profile>,
    detail: bool,
    frames: usize,
}

impl WindowGame<Controls3d> for Route {
    type Error = Box<dyn std::error::Error>;

    fn resize(&mut self, size: [u32; 2], retrying: bool) -> Result<()> {
        self.viewer.resize(size, retrying)
    }

    fn update(&mut self, input: &mut Controls3d, elapsed: Duration) -> Result<()> {
        let v = &mut self.viewer;
        if self.profile.is_none() {
            if v.changed.elapsed() > Duration::from_secs(55) {
                return Err("benchmark warmup timed out".into());
            }
            if v.ready >= 16 {
                if !v.renderer.wait_idle(Duration::from_secs(15))? {
                    return Err("warmup drain timed out".into());
                }
                self.profile = Some(gpu::Profile::start(
                    &mut v.renderer,
                    v.request.shots.len(),
                    self.detail,
                )?);
            }
        }
        if self.profile.is_some() {
            v.pose = v
                .request
                .shots
                .front()
                .ok_or("missing benchmark pose")?
                .viewpoint;
            // WindowHost checks quit before the following update.
            input.quit |= v.request.shots.len() == 1;
        }
        v.update(input, elapsed)
    }

    fn draw(&mut self) -> Result<Presentation> {
        let outcome = self.viewer.draw()?;
        if let Some(p) = &mut self.profile {
            if !matches!(outcome, Presentation::Presented(_)) {
                return Err("presentation interrupted during GPU profile".into());
            }
            // Same isolated frame measurement as the game's --gpu-profile.
            if !self.viewer.renderer.wait_idle(Duration::from_secs(15))? {
                return Err("GPU profile drain timed out".into());
            }
            p.poll(&mut self.viewer.renderer);
            self.frames += 1;
            self.viewer.request.shots.pop_front();
        }
        Ok(outcome)
    }

    fn presented(&mut self, interval: Duration) {
        self.viewer.presented(interval);
    }
}

pub(in crate::desktop) fn run(
    assets: &Path,
    request: Request,
    options: Options,
    detail: bool,
) -> Result<()> {
    let count = request.shots.len();
    if count == 0 || request.candidate.is_some() || request.shots.iter().any(|s| s.after) {
        return Err("GPU replay needs a nonempty base-only shot sequence".into());
    }
    let host = WindowHost::open(
        "Sashiko GPU profile",
        request.viewpoint.extent,
        Controls3d::default(),
        Duration::from_secs(20),
    )?;
    let mut viewer = Viewer::open(assets, request, options, host.window(), false)?;
    viewer.pose = viewer.request.shots[0].viewpoint;
    let mut route = Route {
        viewer,
        profile: None,
        detail,
        frames: 0,
    };
    let result = host.run(&mut route, None, Duration::from_secs(60));
    route.viewer.close()?;
    result?;
    if route.frames != count {
        return Err("incomplete GPU profile".into());
    }
    route.profile.ok_or("missing GPU profile")?.report(count)
}
