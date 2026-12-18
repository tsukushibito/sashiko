use super::{Controls, Result, RuntimeConfig, SIZE, Scene, Stage, WAIT, WindowRenderer};
use sashiko::{
    profiling::{FrameProfiler, cpu_times},
    window::{FrameThread, Presentation, WindowGame},
};
use sashiko_renderer::core::PresentOutcome;
use serde_json::json;
use std::{
    fs::File,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(clap::Args)]
pub(super) struct Options {
    #[arg(long)]
    scene: Option<Scene>,
    #[arg(long)]
    user: Option<PathBuf>,
    #[arg(long)]
    no_vsync: bool,
    #[arg(long)]
    frames: Option<usize>,
    #[arg(long, default_value_t = 0)]
    profile_warmup: usize,
    #[arg(long, default_value = "system")]
    frame_thread: String,
    #[arg(long)]
    cpu_times: Option<PathBuf>,
    #[arg(long, conflicts_with = "frame_intervals")]
    frame_profile: Option<PathBuf>,
    #[arg(long)]
    frame_intervals: Option<PathBuf>,
}

struct Run {
    stage: Stage,
    renderer: WindowRenderer,
    profiler: Option<FrameProfiler>,
    intervals: Vec<f64>,
    completed: usize,
    warmup: usize,
    end: usize,
    cpu: [Option<std::io::Result<[u64; 2]>>; 2],
}
impl Run {
    fn sample_cpu(&mut self) {
        if self.completed == self.warmup || self.completed == self.end {
            self.cpu[usize::from(self.completed == self.end)] = Some(cpu_times());
        }
    }
}
impl WindowGame<Controls> for Run {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        if size != SIZE {
            return Err("measurement interrupted by resize".into());
        }
        Ok(())
    }
    fn update(&mut self, _: &mut Controls, _: Duration) -> Result<()> {
        self.stage
            .update(&mut self.renderer, self.completed as u32 + 1, false)
    }
    fn draw(&mut self) -> Result<Presentation> {
        let result = self.renderer.draw(|frame| self.stage.draw(frame))?;
        if let Some(p) = &mut self.profiler {
            p.poll(&mut self.renderer, self.completed);
        }
        Ok(match result {
            PresentOutcome::Presented { .. } => Presentation::Presented(Instant::now()),
            PresentOutcome::RecreateRequired => return Err("measurement surface changed".into()),
            _ => Presentation::Retry,
        })
    }
    fn presented(&mut self, interval: Duration) {
        self.completed += 1;
        self.sample_cpu();
        if self.profiler.is_none() {
            self.intervals.push(interval.as_secs_f64() * 1000.);
        }
    }
}

pub(super) fn run(args: Options, assets: &Path, backend: RuntimeConfig) -> Result<()> {
    let scene = args.scene.ok_or("expected --scene")?;
    let end = args.frames.ok_or("expected --frames")?;
    let warmup = args.profile_warmup;
    if warmup >= end
        || end > 36_000
        || (args.frame_profile.is_none() && args.frame_intervals.is_none())
    {
        return Err("expected a bounded measurement and a profile or interval output".into());
    }
    let cpu = args.cpu_times.ok_or("expected --cpu-times")?;
    let (host, mut renderer, stage) = super::open(assets, backend, scene, SIZE, false)?;
    if args.no_vsync {
        renderer.set_vsync(false)?;
    }
    let mut policy = FrameThread::default();
    let status = policy.set(serde_json::from_value(json!(args.frame_thread))?)?;
    let profiler = args
        .frame_profile
        .as_ref()
        .map(|_| FrameProfiler::start(&mut renderer, end))
        .transpose()?;
    let mut game = Run {
        stage,
        renderer,
        profiler,
        intervals: Vec::with_capacity(if args.frame_intervals.is_some() {
            end
        } else {
            0
        }),
        completed: 0,
        warmup,
        end,
        cpu: [None, None],
    };
    game.sample_cpu();
    host.run(&mut game, Some(end), WAIT)?;
    policy.set(sashiko::FrameThreadPolicy::System)?;
    if let (Some(trace), Some(path)) = (game.profiler, args.frame_profile) {
        trace.finish(&mut game.renderer)?.write(&path)?;
    }
    if let Some(path) = args.frame_intervals {
        serde_json::to_writer(File::create_new(path)?, &game.intervals)?;
    }
    let [start, finish] = game.cpu;
    let [thread, process] = start.ok_or("missing warmup boundary")??;
    let [last, total] = finish.ok_or("missing final boundary")??;
    serde_json::to_writer(
        File::create_new(cpu)?,
        &json!({
            "frames":end-warmup, "thread_ns":last-thread, "process_ns":total-process, "frame_thread":status,
        }),
    )?;
    super::close(game.renderer.into_runtime()?)
}
