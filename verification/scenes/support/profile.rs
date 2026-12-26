#[cfg(feature = "memory-profiling")]
use sashiko_renderer_pbr::core::measurement::{CountingAllocator, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

use super::{Controls, Result, Stage, WAIT, WindowHost, WindowRenderer};
use sashiko::{
    profiling::{FrameProfiler, cpu_times},
    window::{FrameSchedule, FrameThread, Presentation, WindowGame},
};
use sashiko_renderer_pbr::core::{PresentMode, PresentOutcome};
use serde_json::json;
use std::{
    fs::File,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(clap::Args)]
#[group(id = "frame_measurement")]
pub(super) struct Options {
    #[arg(long)]
    pub(super) user: Option<PathBuf>,
    /// Request immediate presentation (may tear).
    #[arg(long, conflicts_with = "present_mode")]
    no_vsync: bool,
    /// Explicit surface policy (fifo, immediate or mailbox).
    #[arg(long)]
    present_mode: Option<PresentMode>,
    /// Cap new update starts per second, independently of presentation.
    #[arg(long)]
    pub(super) max_fps: Option<std::num::NonZeroU16>,
    /// Earliest presentation attempt in microseconds from the scheduled frame start.
    #[arg(long, requires_all = ["max_fps", "frames"], value_parser = clap::value_parser!(u32).range(1..))]
    present_offset_us: Option<u32>,
    #[arg(long)]
    pub(super) frames: Option<usize>,
    #[arg(long, default_value_t = 0)]
    profile_warmup: usize,
    #[cfg(feature = "memory-profiling")]
    #[arg(long)]
    memory_start: Option<usize>,
    #[arg(long, default_value = "system")]
    pub(super) frame_thread: String,
    #[arg(long)]
    cpu_times: Option<PathBuf>,
    #[arg(long, conflicts_with = "frame_intervals")]
    frame_profile: Option<PathBuf>,
    /// Split the first executed pass with this exact name after its leading barriers.
    #[arg(long, requires_all = ["frame_profile", "frames", "vulkan"], conflicts_with = "frame_intervals",
        value_parser = clap::builder::NonEmptyStringValueParser::new())]
    vulkan_split_pass: Option<String>,
    #[arg(long)]
    frame_intervals: Option<PathBuf>,
}

impl Options {
    pub(super) fn configure_window(
        &self,
        host: &mut WindowHost<Controls>,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        if let Some(mode) = self
            .present_mode
            .or(self.no_vsync.then_some(PresentMode::Immediate))
        {
            renderer.set_present_mode(mode)?;
        }
        host.set_max_fps(self.max_fps);
        Ok(())
    }
}

struct Run {
    extent: [u32; 2],
    stage: Stage,
    renderer: WindowRenderer,
    profiler: Option<FrameProfiler>,
    intervals: Vec<f64>,
    offset: Option<Duration>,
    schedule: Option<FrameSchedule>,
    completed: usize,
    warmup: usize,
    end: usize,
    #[cfg(feature = "memory-profiling")]
    samples: [Snapshot; 2],
    cpu: [Option<std::io::Result<[u64; 2]>>; 2],
}
impl Run {
    fn sample_cpu(&mut self) {
        if self.completed == self.warmup || self.completed == self.end {
            #[cfg(feature = "memory-profiling")]
            {
                self.samples[usize::from(self.completed == self.end)] = Snapshot::now();
            }
            self.cpu[usize::from(self.completed == self.end)] = Some(cpu_times());
        }
    }
}
impl WindowGame<Controls> for Run {
    type Error = Box<dyn std::error::Error>;
    fn scheduled(&mut self, schedule: FrameSchedule) {
        self.schedule = Some(schedule);
    }
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        if size != self.extent {
            return Err("measurement interrupted by resize".into());
        }
        Ok(())
    }
    fn update(&mut self, _: &mut Controls, _: Duration) -> Result<()> {
        self.stage
            .update(&mut self.renderer, self.completed as u32 + 1, false)
    }
    fn draw(&mut self) -> Result<Presentation> {
        let result = self.renderer.draw_with_pacing(
            |frame| self.stage.draw(frame),
            || {
                if let Some((clock, offset)) = self.schedule.zip(self.offset) {
                    clock.wait_before_present(offset);
                }
            },
        )?;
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

pub(super) fn run(
    args: &Options,
    extent: [u32; 2],
    steady_state: bool,
    retire_streams: impl FnOnce(&mut Stage, &mut WindowRenderer) -> Result<()>,
    open: impl FnOnce() -> Result<(WindowHost<Controls>, WindowRenderer, Stage)>,
) -> Result<()> {
    #[cfg(not(feature = "memory-profiling"))]
    let _ = steady_state;
    let end = args.frames.ok_or("expected --frames")?;
    let warmup = args.profile_warmup;
    #[cfg(feature = "memory-profiling")]
    if args.memory_start.is_some_and(|n| n != warmup || n == 0) {
        return Err("memory measurement must start at the positive warmup boundary".into());
    }
    if warmup >= end
        || end > 36_000
        || (args.frame_profile.is_none() && args.frame_intervals.is_none())
    {
        return Err("expected a bounded measurement and a profile or interval output".into());
    }
    let cpu = args.cpu_times.as_ref().ok_or("expected --cpu-times")?;
    let (mut host, mut renderer, stage) = open()?;
    args.configure_window(&mut host, &mut renderer)?;
    let mut policy = FrameThread::default();
    let status = policy.set(serde_json::from_value(json!(&args.frame_thread))?)?;
    let profiler = args
        .frame_profile
        .as_ref()
        .map(|_| {
            FrameProfiler::start_with_split(&mut renderer, end, args.vulkan_split_pass.as_deref())
        })
        .transpose()?;
    let mut game = Run {
        extent,
        stage,
        renderer,
        profiler,
        intervals: Vec::with_capacity(if args.frame_intervals.is_some() {
            end
        } else {
            0
        }),
        completed: 0,
        offset: args
            .present_offset_us
            .map(|us| Duration::from_micros(us.into())),
        schedule: None,
        warmup,
        end,
        cpu: [None, None],
        #[cfg(feature = "memory-profiling")]
        samples: Default::default(),
    };
    game.sample_cpu();
    host.run(&mut game, Some(end), WAIT)?;
    #[cfg(feature = "memory-profiling")]
    let before_drain = Snapshot::now();
    retire_streams(&mut game.stage, &mut game.renderer)?;
    #[cfg(feature = "memory-profiling")]
    {
        let steady = game.samples[1].since(game.samples[0]);
        if !game.renderer.wait_idle(WAIT)? {
            return Err("memory profile drain timed out".into());
        }
        let drain = Snapshot::now().since(before_drain);
        println!("frame {}..last presentation {:?}", warmup, steady);
        println!("renderer drain {drain:?}");
        println!(
            "renderer memory {}",
            sashiko::profiling::renderer_memory(game.renderer.runtime_info())?
        );
        if args.memory_start.is_some()
            && steady_state
            && !(steady.is_allocation_free() && drain.is_allocation_free())
        {
            return Err("profile exceeded its prepared memory budget".into());
        }
    }
    policy.set(sashiko::FrameThreadPolicy::System)?;
    if let (Some(trace), Some(path)) = (game.profiler, &args.frame_profile) {
        trace.finish(&mut game.renderer)?.write(path)?;
    }
    if let Some(path) = &args.frame_intervals {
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
    game.stage.finish(game.renderer)
}
