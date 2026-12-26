use crate::audio;
use crate::journey::Journey;
use crate::tour::Tour;
use crate::{Game, Progress};
use crate::{
    controls,
    menu::{Effect, Menu, Page, Settings},
};
use sashiko::{
    App,
    save::{SaveSlot, user_directory},
    streaming::capacity::{Importance, Outcome, Pending},
    window::{CursorGrabMode, NativeWindow, Presentation, WindowGame, WindowHost},
};
use sashiko_renderer_pbr::{
    PipelineResult as Result, WindowRenderer, WindowRendererConfig,
    core::{PresentOutcome, runtime::RuntimeConfig},
    techniques::Technique,
    view::ViewId,
};
use std::{
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
#[cfg(feature = "editor")]
pub(crate) mod editor;
mod geometry;
#[cfg(feature = "capture")]
mod gpu;
mod hud;
#[cfg(all(feature = "qa", feature = "capture"))]
mod inspection;
#[cfg(feature = "visual-qa")]
mod quality;
mod render_jobs;
mod resolution;
#[cfg(feature = "review")]
pub(crate) mod review;
mod scene;
mod shadows;
#[cfg(feature = "capture")]
mod stream_check;
const VERTICAL_FOV: f32 = 58.;
use controls::{Command, Controls};

// Held axes follow the latest sample. Preserve edges and accumulated mouse travel.
fn merge_input(input: &mut crate::Input, previous: crate::Input) {
    input.look[0] += previous.look[0];
    input.look[1] += previous.look[1];
    input.jump |= previous.jump;
    input.dodge |= previous.dodge;
    input.echo |= previous.echo;
    input.use_item |= previous.use_item;
    input.lock |= previous.lock;
}

#[test]
fn held_tick_consumes_edges_and_mouse_travel_once() {
    use crate::Input;
    let mut slot = Pending::new(Importance::Required);
    for i in 0..3 {
        slot.coalesce(
            Input {
                walk: [i as f32, 0.],
                look: [1., -1.],
                jump: i == 0,
                ..Default::default()
            },
            merge_input,
        );
        let result = slot.poll::<()>(|input| {
            assert!(input.jump);
            assert_eq!(input.walk[0], i as f32);
            assert_eq!(input.look, [(i + 1) as f32, -(i + 1) as f32]);
            Ok(i == 2)
        });
        assert_eq!(
            result,
            Ok(Some(if i < 2 {
                Outcome::Blocked
            } else {
                Outcome::Accepted
            }))
        );
    }
    slot.coalesce(Input::default(), merge_input);
    assert_eq!(
        slot.poll::<()>(|input| Ok(*input == Input::default())),
        Ok(Some(Outcome::Accepted))
    );
}

#[cfg(feature = "memory-profiling")]
use sashiko_renderer_pbr::core::measurement::{CountingAllocator, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

impl Menu {
    fn editing(&self) -> bool {
        #[cfg(feature = "editor")]
        if self.page == Page::Play && self.editor.as_ref().is_some_and(|e| e.active) {
            return true;
        }
        false
    }
    fn focus(&self, g: &Game) -> sashiko::math::Vec3 {
        #[cfg(feature = "editor")]
        if let Some(e) = &self.editor
            && e.active
        {
            return g.world.layout().position(e.cursor);
        }
        g.player
    }
}
enum Profile {
    Disk {
        save: SaveSlot,
        settings: SaveSlot,
    },
    #[cfg(all(feature = "qa", feature = "capture"))]
    Memory(Journey),
}

impl Profile {
    fn progress(&mut self, new: Option<Journey>) -> Result<Journey> {
        match self {
            Self::Disk { save, .. } => Ok(match new {
                Some(value) => save.update(|p| *p = value)?,
                None => save.read()?,
            }),
            #[cfg(all(feature = "qa", feature = "capture"))]
            Self::Memory(saved) => {
                if let Some(new) = new {
                    *saved = new;
                }
                Ok(*saved)
            }
        }
    }
    fn settings(&self, value: Settings) -> Result<()> {
        match self {
            Self::Disk { settings, .. } => {
                settings.update(|p: &mut Settings| *p = value)?;
            }
            #[cfg(all(feature = "qa", feature = "capture"))]
            Self::Memory(_) => {}
        }
        Ok(())
    }
}

struct Session {
    #[cfg(feature = "visual-qa")]
    quality: Option<sashiko_qa_core::Controller>,
    native: Arc<NativeWindow>,
    renderer: WindowRenderer,
    budget: Option<resolution::Budget>,
    view: scene::View,
    hud: hud::Hud,
    menu: Menu,
    frame_thread: sashiko::window::FrameThread,
    app: App<Game>,
    size: [u32; 2],
    grabbed: bool,
    profile_data: Profile,
    initial_weather: Option<crate::weather::Playback>,
    #[cfg(all(feature = "qa", feature = "capture"))]
    media: Option<inspection::Stream>,
    sound: Option<audio::Music>,
    pilot: Option<Tour>,
    pending_input: Pending<crate::Input>,
    stride: u32,
    #[cfg(feature = "memory-profiling")]
    baseline: Option<Snapshot>,
    #[cfg(feature = "memory-profiling")]
    last_presented: Snapshot,
    #[cfg(feature = "memory-profiling")]
    memory_start: u64,
    #[cfg(feature = "memory-profiling")]
    upload_bytes: u64,
    #[cfg(feature = "memory-profiling")]
    peak_upload_bytes: usize,
    #[cfg(feature = "memory-profiling")]
    upload_frames: u64,
    timings: Vec<f64>,
    #[cfg(feature = "capture")]
    cpu: [Duration; 3],
    #[cfg(feature = "capture")]
    worst: (Duration, u64, [Duration; 3]),
    quit: bool,
    #[cfg(feature = "capture")]
    shot: Option<(PathBuf, u64)>,
    #[cfg(feature = "capture")]
    encode: Option<std::thread::JoinHandle<std::io::Result<()>>>,
    #[cfg(feature = "capture")]
    profile: Option<gpu::Profile>,
    #[cfg(feature = "capture")]
    cpu_window: Option<gpu::CpuWindow>,
    #[cfg(feature = "frame-profiling")]
    trace: Option<sashiko::profiling::FrameProfiler>,
    #[cfg(feature = "frame-profiling")]
    stall: Option<usize>,
    #[cfg(feature = "capture")]
    resize_check: Option<u8>,
    #[cfg(feature = "capture")]
    stress: Option<stream_check::Reversals>,
    #[cfg(feature = "capture")]
    forest_tour: bool,
    frames: u64,
}
fn hz() -> NonZeroU32 {
    NonZeroU32::new(60).unwrap()
}
impl Session {
    fn start(&mut self, new: bool) -> Result<()> {
        let saved = self.profile_data.progress(new.then(|| Journey {
            progress: Progress::default(),
            weather: self.initial_weather.unwrap_or_default(),
        }))?;
        self.restart(
            saved.progress,
            self.initial_weather.unwrap_or(saved.weather),
        )
    }

    fn restart(&mut self, progress: Progress, weather: crate::weather::Playback) -> Result<()> {
        let mut game = Game::with_weather(progress, self.app.game.world.streams().clone(), weather);
        game.world
            .set_layout(self.app.game.world.layout().clone())?;
        #[cfg(feature = "editor")]
        if let Some(editor) = &mut self.menu.editor {
            editor.active = false;
        }
        self.pending_input.cancel();
        self.view.reset_effects(&game)?;
        self.app = App::new(game, hz());
        self.renderer.cut_camera(
            self.app
                .game
                .view
                .view(ViewId(0), self.size, VERTICAL_FOV, [0.08, 1350.])?
                .camera,
        )?;
        self.menu.has_save = true;
        self.menu
            .show(if progress.won { Page::End } else { Page::Play });
        audio::Music::command(&mut self.sound, |s| s.restart(&self.app.game))?;
        Ok(())
    }
    fn command(
        &mut self,
        c: Command,
        advance: impl FnOnce(&mut Game, crate::Input) -> Result<bool>,
    ) -> Result<()> {
        let previous = (self.menu.page, self.menu.row);
        let effect = self.menu.route(&c);
        if previous.0 != self.menu.page || matches!(effect, Effect::Start(_)) {
            audio::Music::command(&mut self.sound, |s| {
                s.menu(self.menu.page, c.back || c.pause, false)
            })?;
        } else if previous.1 != self.menu.row || matches!(effect, Effect::Settings) {
            audio::Music::command(&mut self.sound, |s| s.menu(self.menu.page, false, true))?;
        }
        match effect {
            Effect::Stay => {
                self.pending_input.cancel();
                return Ok(());
            }
            Effect::Start(new) => return self.start(new),
            Effect::Settings => {
                let settings = self.menu.settings;
                self.menu.applied_cpu = self.frame_thread.set(settings.frame_thread)?.applied;
                self.profile_data.settings(settings)?;
                audio::Music::command(&mut self.sound, |s| s.volume(settings.volume))?;
                return Ok(());
            }
            Effect::Exit => {
                self.quit = true;
                return Ok(());
            }
            Effect::Play => {}
        }
        let m = &mut self.menu;
        let g = &mut self.app.game;
        #[cfg(feature = "editor")]
        if let Some(e) = &mut m.editor {
            let prior = e.active;
            if e.tick(g, &c) {
                self.pending_input.cancel();
                if e.active != prior {
                    self.renderer.cut_camera(
                        g.view
                            .view(ViewId(0), self.size, VERTICAL_FOV, [0.08, 1350.])?
                            .camera,
                    )?;
                }
                return Ok(());
            }
        }
        let before = g.progress;
        let accepted = if self.pilot.is_some() {
            // The tour regenerates the command from the unadvanced tick.
            advance(g, c.input)?
        } else {
            self.pending_input.coalesce(c.input, merge_input);
            self.pending_input.poll(|input| advance(g, *input))? == Some(Outcome::Accepted)
        };
        if !accepted {
            return Ok(());
        }
        self.view.tick_effects(g, before)?;
        if g.progress != before && self.pilot.is_none() {
            self.profile_data.progress(Some(Journey::checkpoint(g)))?;
        }
        if g.dead > 0 {
            m.show(Page::Defeat);
        }
        if g.progress.won {
            m.show(Page::End);
        }
        audio::Music::command(&mut self.sound, |s| s.play(g, before))?;
        Ok(())
    }
    fn sync_view(&mut self) -> Result<()> {
        let g = &self.app.game;
        let camera = g
            .view
            .view(ViewId(0), self.size, VERTICAL_FOV, [0.08, 1350.])?;
        #[cfg(feature = "capture")]
        let camera = if self.view.forest_trial() {
            crate::valley::forest_trial::camera(self.frames).view(
                ViewId(0),
                self.size,
                VERTICAL_FOV,
                [0.25, 2900.],
            )?
        } else {
            camera
        };
        self.renderer.set_camera(camera.camera);
        #[cfg(feature = "frame-profiling")]
        let scene = sashiko::profiling::zone("scene");
        #[cfg(feature = "tracy")]
        let zone = sashiko::profiling::tracy::span!("valley.scene");
        self.view
            .sync(g, &mut self.menu, &mut self.renderer, camera)?;
        #[cfg(feature = "frame-profiling")]
        drop(scene);
        #[cfg(feature = "tracy")]
        drop(zone);
        #[cfg(all(feature = "qa", feature = "capture"))]
        if self.media.is_some() {
            return Ok(());
        }
        #[cfg(feature = "frame-profiling")]
        let _audio = sashiko::profiling::zone("audio");
        audio::Music::command(&mut self.sound, |s| {
            s.stream(self.menu.focus(g), g.world.streams())
        })?;
        Ok(())
    }
    fn cursor(&mut self, wanted: bool) -> Result<()> {
        if wanted != self.grabbed {
            self.native.set_cursor_grab(if wanted {
                CursorGrabMode::Confined
            } else {
                CursorGrabMode::None
            })?;
            self.native.set_cursor_visible(!wanted);
            self.grabbed = wanted;
        }
        Ok(())
    }
    #[cfg(feature = "capture")]
    fn finish_capture(&mut self) -> Result<()> {
        if self.shot.is_some() {
            self.renderer.wait_idle(Duration::from_secs(15))?;
            self.collect()?;
            if self.shot.is_some() {
                return Err("missed screen capture".into());
            }
        }
        if let Some(job) = self.encode.take() {
            job.join().map_err(|_| "capture writer panicked")??;
        }
        Ok(())
    }
    #[cfg(feature = "capture")]
    fn collect(&mut self) -> Result<()> {
        if let Some(image) = self.renderer.take_capture()? {
            #[cfg(feature = "qa")]
            if let Some(stream) = &mut self.media {
                return stream.receive(image.tag, image.extent, image.bytes);
            }
            if self.forest_tour
                && let Some(exposure) = image.exposure
            {
                eprintln!(
                    "forest frame {} base EV {:.3} exposure scale {:.8}",
                    image.tag, exposure.base_ev, exposure.effective_scale
                );
            }
            let (path, _) = self.shot.take().ok_or("unexpected capture")?;
            // One bounded diagnostic snapshot. Never encode PNG on the
            // presentation thread. Join the writer and propagate errors at exit.
            let extent = image.extent;
            let mut rgba = image.bytes.to_vec();
            self.encode = Some(
                std::thread::Builder::new()
                    .name("capture PNG".into())
                    .spawn(move || write_png(&path, extent, &mut rgba))?,
            );
        }
        Ok(())
    }
}
#[cfg(feature = "capture")]
fn write_png(path: &Path, extent: [u32; 2], rgba: &mut [u8]) -> std::io::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut png = png::Encoder::new(file, extent[0], extent[1]);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    for pixel in rgba.as_chunks_mut::<4>().0 {
        for v in &mut pixel[..3] {
            let f = *v as f32 / 255.;
            *v = (255.
                * if f <= 0.0031308 {
                    12.92 * f
                } else {
                    1.055 * f.powf(1. / 2.4) - 0.055
                })
            .round() as u8;
        }
        pixel[3] = 255;
    }
    png.write_header()?.write_image_data(rgba)?;
    Ok(())
}
impl WindowGame<Controls> for Session {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        #[cfg(feature = "capture")]
        if let Some(check) = &mut self.resize_check {
            match size {
                [960, 540] => *check |= 1,
                [1280, 720] if *check == 1 => *check |= 2,
                _ => (),
            }
        }
        self.size = size;
        self.view.drain(&mut self.renderer)?;
        self.renderer.resize(size, self.view.assets())?;
        Ok(())
    }
    fn update(&mut self, inputs: &mut Controls, elapsed: Duration) -> Result<()> {
        #[cfg(feature = "capture")]
        let start = Instant::now();
        if self.quit {
            inputs.request_quit();
        }
        #[cfg(feature = "capture")]
        if self.forest_tour {
            stream_check::forest_view(&mut self.app.game, self.frames);
            return self.sync_view();
        }
        let focus = inputs.devices.focused();
        if !focus && self.menu.page == Page::Play && self.pilot.is_none() {
            self.pending_input.cancel();
            self.menu.show(Page::Pause);
        }
        self.menu.pad = inputs.devices.using_gamepad();
        self.cursor(
            self.menu.page == Page::Play && self.pilot.is_none() && focus && !self.menu.editing(),
        )?;
        let count = if self.pilot.is_some() {
            u128::from(self.stride)
        } else {
            self.app
                .elapsed_ticks(elapsed.min(Duration::from_millis(100)))
        };
        #[cfg(feature = "capture")]
        let count = if self.view.forest_trial() {
            // The flight has its own ground and camera. Keep wind and sky
            // moving without streaming unused Valley physics or terrain.
            self.app.game.clock += u64::from(self.stride);
            0
        } else if self.stress.is_some() {
            self.reverse()?;
            0
        } else {
            count
        };
        #[cfg(feature = "frame-profiling")]
        let simulation = sashiko::profiling::zone("simulation");
        for _ in 0..count {
            let mut cmd = controls::sample(inputs, self.menu.settings.sensitivity);
            if cmd.reload_post || cmd.toggle_post {
                self.view
                    .change_post(cmd.reload_post, cmd.toggle_post, &mut self.renderer)?;
            }
            if let Some(p) = &mut self.pilot {
                if self.menu.page != Page::Play {
                    inputs.request_quit();
                    break;
                }
                cmd = Command {
                    input: p.step(&self.app.game)?,
                    ..Default::default()
                };
            }
            if self.menu.page == Page::Title {
                self.view.title_effects(&self.app.game);
            }
            self.command(cmd, |g, i| Ok(g.tick(i)))?;
        }
        #[cfg(feature = "capture")]
        let simulated = Instant::now();
        #[cfg(feature = "frame-profiling")]
        {
            drop(simulation);
            sashiko::profiling::count("ticks", count as u64);
            if self.trace.is_some() && self.stall == Some(self.frames as usize + 1) {
                let _delay = sashiko::profiling::zone("test_stall");
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        self.sync_view()?;
        #[cfg(feature = "capture")]
        {
            self.cpu[0] += simulated - start;
            self.cpu[1] += simulated.elapsed();
        }
        Ok(())
    }
    fn draw(&mut self) -> Result<Presentation> {
        #[cfg(feature = "capture")]
        let start = Instant::now();
        #[cfg(feature = "capture")]
        self.collect()?;
        let draw = |frame: &mut sashiko_renderer_pbr::Frame<'_>| {
            let hud = Some(&mut self.hud);
            #[cfg(feature = "capture")]
            let hud = hud.filter(|_| !self.forest_tour);
            #[cfg(feature = "tracy")]
            let _drawing = sashiko::profiling::tracy::span!("valley.draw");
            self.view.draw(frame, hud, &self.app.game, &self.menu)?;
            #[cfg(feature = "frame-profiling")]
            sashiko::profiling::count("upload_bytes", frame.graph().inline_upload_bytes() as u64);
            #[cfg(feature = "memory-profiling")]
            {
                // A queued image may be presented on a later retry without
                // recording again. Count the payload once, at graph recording.
                let bytes = frame.graph().inline_upload_bytes();
                self.upload_bytes += bytes as u64;
                self.peak_upload_bytes = self.peak_upload_bytes.max(bytes);
                self.upload_frames += 1;
            }
            Ok(())
        };
        #[cfg(feature = "capture")]
        let wants_capture = self.shot.as_ref().is_some_and(|(_, n)| *n == self.frames);
        #[cfg(all(feature = "capture", feature = "qa"))]
        let wants_capture = wants_capture
            || self
                .media
                .as_ref()
                .is_some_and(|m| m.requested(self.frames));
        #[cfg(feature = "capture")]
        let outcome = if self.renderer.capture_available() && wants_capture {
            self.renderer.draw_with_capture(
                self.frames,
                sashiko_renderer_pbr::CapturePlane::DisplayColor,
                draw,
            )?
        } else {
            self.renderer.draw(draw)?
        };
        #[cfg(not(feature = "capture"))]
        let outcome = self.renderer.draw(draw)?;
        #[cfg(feature = "capture")]
        if let Some(profile) = &mut self.profile {
            // Only the isolated GPU benchmark serializes presentation. Pending
            // queries and completed samples share the presenter's slots.
            if matches!(outcome, PresentOutcome::Presented { .. })
                && !self.renderer.wait_idle(Duration::from_secs(15))?
            {
                return Err("GPU profile drain timed out".into());
            }
            if let (Some(timing), Some(control)) =
                (profile.poll(&mut self.renderer), &mut self.budget)
            {
                control.observe(&mut self.renderer, timing)?;
            }
        }
        #[cfg(feature = "frame-profiling")]
        if let Some(trace) = &mut self.trace
            && let (Some(sample), Some(control)) = (
                trace.poll(&mut self.renderer, self.frames as usize),
                &mut self.budget,
            )
        {
            control.observe(&mut self.renderer, sample)?;
        }
        if let Some(control) = &mut self.budget {
            // Without the explicit benchmark, consume only retired GPU
            // timestamps. Streaming, present and the next draw may overlap.
            while let Some(metrics) = self.renderer.take_graph_profile() {
                control.observe(&mut self.renderer, metrics.gpu)?;
            }
        }
        #[cfg(feature = "capture")]
        {
            self.cpu[2] += start.elapsed();
        }
        Ok(match outcome {
            PresentOutcome::Presented { .. } => Presentation::Presented(Instant::now()),
            PresentOutcome::RecreateRequired => Presentation::Resize,
            _ => {
                #[cfg(feature = "frame-profiling")]
                let _retry = sashiko::profiling::zone("retry_transfer");
                self.view
                    .retry_transfer(&self.app.game, &mut self.renderer)?;
                Presentation::Retry
            }
        })
    }
    fn presented(&mut self, interval: Duration) {
        self.frames += 1;
        self.view.pace(interval);
        #[cfg(feature = "capture")]
        {
            if let Some(window) = &mut self.cpu_window {
                window.observe(self.frames as usize);
            }
            if self.frames > 120 && interval > self.worst.0 {
                self.worst = (interval, self.frames, self.cpu);
            }
            self.cpu = [Duration::ZERO; 3];
        }
        #[cfg(feature = "memory-profiling")]
        {
            self.last_presented = Snapshot::now();
            if self.frames == self.memory_start {
                self.baseline = Some(self.last_presented);
            }
        }
        #[cfg(feature = "capture")]
        if self.resize_check.is_some() && matches!(self.frames, 24 | 72) {
            let mut size = self.native.inner_size();
            (size.width, size.height) = if self.frames == 24 {
                (960, 540)
            } else {
                (1280, 720)
            };
            let _ = self.native.request_inner_size(size);
        }
        if self.timings.len() < self.timings.capacity() {
            self.timings.push(interval.as_secs_f64() * 1000.);
        }
    }
}
fn report(samples: &mut [f64]) {
    if samples.is_empty() {
        return;
    }
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    let slow = n - samples.partition_point(|&ms| ms <= 25.);
    println!(
        "{n} frames  {:.1} fps  median {:.2} ms  p95 {:.2} ms  p99 {:.2} ms  max {:.2} ms  >25 ms {slow}",
        1000. * n as f64 / samples.iter().sum::<f64>(),
        samples[n / 2],
        samples[n * 95 / 100],
        samples[n * 99 / 100],
        samples[n - 1]
    );
}
#[cfg(all(feature = "qa", feature = "capture"))]
fn close_inspection(mut session: Session) -> Result<()> {
    session.finish_capture()?;
    session.view.drain(&mut session.renderer)?;
    let mut rt = session.renderer.into_runtime()?;
    session.view.close(&mut rt)?;
    validation(rt)
}

fn validation(rt: sashiko_renderer_pbr::core::runtime::Runtime) -> Result<()> {
    let strict = cfg!(feature = "development-validation");
    if let Some(vk) = rt.as_vulkan() {
        let monitor = vk.validation_monitor();
        drop(rt);
        let r = monitor.report();
        if !r.is_clean()
            || strict
                && (r.core_validation != Some(true) || r.synchronization_validation != Some(true))
        {
            return Err(format!("{r:#?}").into());
        }
    } else if let Some(dx) = rt.as_d3d12() {
        let monitor = dx.validation_monitor();
        drop(rt);
        let r = monitor.snapshot();
        if !r.is_clean()
            || strict
                && !(r.debug_layer_enabled && r.gpu_based_validation_enabled && r.teardown_checked)
        {
            return Err(format!("{r:#?}").into());
        }
    }
    Ok(())
}
pub fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    let arg = |s: &str| args.windows(2).find(|a| a[0] == s).map(|a| a[1].clone());
    let technique = if has("--technique") {
        arg("--technique")
            .as_deref()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or("expected a technique name")?
            .parse::<Technique>()?
    } else {
        Technique::default()
    };
    #[cfg(not(feature = "capture"))]
    if has("--gpu-passes") {
        return Err("build with --features capture for pass profiling".into());
    }
    if has("--frame-thread")
        && (!cfg!(feature = "capture") || !has("--tour") || has("--review-session"))
    {
        return Err("--frame-thread requires a capture build and --tour".into());
    }
    if has("--visual-qa") {
        if !cfg!(feature = "visual-qa") || !has("--inspect-stdio") || arg("--visual-qa").is_none() {
            return Err(
                "use an isolated visual-qa build with --inspect-stdio and a fresh run".into(),
            );
        }
        let mut arguments = args.iter().skip(1);
        while let Some(flag) = arguments.next() {
            match flag.to_str() {
                Some("--assets" | "--visual-qa") => {
                    arguments.next().ok_or("missing QA path")?;
                }
                Some("--inspect-stdio" | "--mute" | "--vulkan") => (),
                _ => return Err("only isolated QA startup flags are permitted".into()),
            }
        }
    }
    if has("--forest-tour") && (!cfg!(feature = "capture") || has("--review-session")) {
        return Err("--forest-tour needs capture and a standalone play session".into());
    }
    if has("--review-session") && (has("--ddgi") || has("--ddgi-approx")) {
        return Err("world comparison requires environment lighting".into());
    }
    if has("--frame-profile")
        && (!cfg!(feature = "frame-profiling")
            || !has("--frames")
            || !has("--tour")
            || [
                "--gpu-profile",
                "--gpu-passes",
                "--shot",
                "--review-session",
                "--inspect-stdio",
            ]
            .iter()
            .any(|s| has(s)))
    {
        return Err("--frame-profile requires frame-profiling, --tour and --frames without isolated capture".into());
    }
    if has("--no-vsync") && has("--present-mode") {
        return Err("choose --present-mode or --no-vsync".into());
    }
    if has("--review-timing") && (has("--present-mode") || has("--max-fps")) {
        return Err("review timing uses its own pacing and --no-vsync".into());
    }
    if has("--review-timing")
        && (!has("--review-session") || has("--gpu-profile") || has("--gpu-passes"))
    {
        return Err(
            "--review-timing requires --review-session and excludes serialized GPU profiling"
                .into(),
        );
    }
    let root = arg("--assets")
        .map(PathBuf::from)
        .unwrap_or(std::env::current_exe()?.with_file_name("valley"));
    #[cfg(feature = "review")]
    if has("--review-session") {
        let request = serde_json::from_slice(&std::fs::read(
            arg("--review-session").ok_or("expected review session JSON")?,
        )?)?;
        let options = review::Options {
            technique,
            no_occlusion: has("--no-occlusion"),
            vulkan: has("--vulkan"),
            virtual_lod_bias: resolution::virtual_lod_bias(&args)?,
            shadows: shadows::ShadowOptions::parse(&args)?,
            froxel: resolution::parse_froxel(&args)?,
            clear_sky: has("--clear-sky"),
        };
        if has("--review-timing") || has("--gpu-profile") || has("--gpu-passes") {
            use review::benchmark::Mode;
            let mode = if has("--review-timing") {
                Mode::Present {
                    vsync: !has("--no-vsync"),
                }
            } else {
                Mode::Gpu {
                    detail: has("--gpu-passes"),
                }
            };
            return review::benchmark::run(&root, request, options, mode);
        }
        return review::run(&root, request, options);
    }
    #[cfg(not(feature = "review"))]
    if has("--review-session") {
        return Err("build with --features review for a world review session".into());
    }
    if has("--local-traveller") {
        crate::Traveller::prepare_local(&root)?;
    }
    #[cfg(feature = "visual-qa")]
    if let Some(path) = arg("--visual-qa") {
        let mut driver = quality::Driver::open(PathBuf::from(path), has("--vulkan"))?;
        let technique = driver.technique()?;
        loop {
            let mut settings = resolution::Settings::parse(&args)?;
            settings.material_lod = driver.material_lod()?;
            play(root.clone(), technique, settings, &args, Some(&mut driver))?;
            if !driver.restarting() {
                return driver.close();
            }
        }
    }
    play(
        root,
        technique,
        resolution::Settings::parse(&args)?,
        &args,
        #[cfg(feature = "visual-qa")]
        None,
    )
}

fn is_forest_trial(world: Option<&str>) -> bool {
    matches!(world, Some("forest" | "forest-faults"))
}

// Keep the full game state off the stack when opening a review session.
// Unoptimized Windows builds otherwise retain both initialization frames.
fn play(
    root: PathBuf,
    technique: Technique,
    mut reconstruction: resolution::Settings,
    args: &[std::ffi::OsString],
    #[cfg(feature = "visual-qa")] mut driver: Option<&mut quality::Driver>,
) -> Result<()> {
    let has = |s: &str| args.iter().any(|a| a == s);
    let arg = |s: &str| args.windows(2).find(|a| a[0] == s).map(|a| a[1].clone());
    let auto = has("--tour") || has("--replay") || has("--record");
    let forest_tour = reconstruction.forest_tour;
    let threads = arg("--render-threads");
    let requested = if has("--render-threads") {
        threads
            .as_deref()
            .and_then(|s| s.to_str())
            .ok_or("missing --render-threads value")?
    } else {
        "auto"
    };
    let jobs = render_jobs::prepare(requested)?;
    #[cfg(feature = "capture")]
    let participants = jobs
        .as_ref()
        .map_or(1, |jobs| jobs.team.parallelism().get());
    // The optional editor executable opens the survey camera on double-click.
    let editing = has("--editor")
        || (cfg!(all(feature = "editor", not(feature = "capture"))) && !auto && !has("--layout"));
    let forest_trial = is_forest_trial(arg("--world").as_deref().and_then(std::ffi::OsStr::to_str));
    if forest_trial {
        if !cfg!(feature = "capture")
            || !has("--tour")
            || forest_tour
            || editing
            || has("--ddgi")
            || has("--ddgi-approx")
        {
            return Err("use --world forest with capture, --tour and environment lighting".into());
        }
        if has("--record") || has("--replay") || has("--skip") {
            return Err("the forest flight has no gameplay recording or replay".into());
        }
        reconstruction.ddgi = scene::Lighting::Off;
    }
    if editing {
        if matches!(
            reconstruction.ddgi,
            scene::Lighting::Directional | scene::Lighting::Approximate
        ) {
            return Err("live terrain editing requires environment lighting".into());
        }
        reconstruction.ddgi = scene::Lighting::Off;
    }
    if editing && !cfg!(feature = "editor") {
        return Err("build with --features editor to use --editor".into());
    }
    #[cfg(all(feature = "qa", not(feature = "capture")))]
    if has("--inspect-stdio") {
        return Err("use --features qa,capture for desktop inspection or --headless".into());
    }
    #[cfg(all(feature = "qa", feature = "capture"))]
    let inspection = has("--inspect-stdio");
    #[cfg(all(feature = "capture", not(feature = "qa")))]
    let inspection = false;
    let user_path = || -> Result<PathBuf> {
        if let Some(path) = arg("--user") {
            Ok(path.into())
        } else {
            Ok(user_directory("echoes-of-the-valley")?)
        }
    };
    #[cfg(all(feature = "qa", feature = "capture"))]
    let data = if inspection {
        if auto
            || editing
            || [
                "--layout",
                "--user",
                "--shot",
                "--frames",
                "--stream-stress",
                "--stream-report",
                "--gpu-profile",
                "--gpu-passes",
                "--check-resize",
            ]
            .into_iter()
            .any(&has)
        {
            return Err(
                "use an isolated QA session without tour, editor, user saves or benchmark flags"
                    .into(),
            );
        }
        if has("--qa-media") || has("--visual-qa") {
            if has("--qa-dir") {
                return Err("in-memory media does not use --qa-dir".into());
            }
            None
        } else {
            let dir =
                PathBuf::from(arg("--qa-dir").ok_or("use --qa-media or supply a new --qa-dir")?);
            std::fs::create_dir(&dir)?;
            Some(dir.canonicalize()?)
        }
    } else {
        if has("--qa-media") {
            return Err("--qa-media requires --inspect-stdio".into());
        }
        Some(user_path()?)
    };
    #[cfg(not(all(feature = "qa", feature = "capture")))]
    let data = Some(user_path()?);
    let layout = data.as_ref().map(|d| SaveSlot::new(d.join("layout")));
    let custom = editing || has("--layout");
    let (profile_data, mut val, has_save) = match &data {
        Some(data) => {
            let path = data.join(if custom { "playtest" } else { "journey" });
            let has_save = path.join("data.json").exists();
            let settings = SaveSlot::new(data.join("options"));
            let val: Settings = settings.read()?;
            (
                Profile::Disk {
                    save: SaveSlot::new(path),
                    settings,
                },
                val,
                has_save,
            )
        }
        #[cfg(all(feature = "qa", feature = "capture"))]
        None => (
            Profile::Memory(Journey::default()),
            Settings::default(),
            false,
        ),
        #[cfg(not(all(feature = "qa", feature = "capture")))]
        None => unreachable!(),
    };
    if has("--frame-thread") {
        let name = arg("--frame-thread").ok_or("missing --frame-thread value")?;
        val.frame_thread = serde_json::from_value(serde_json::Value::String(
            name.to_string_lossy().into_owned(),
        ))
        .map_err(|_| "--frame-thread expects system, high-qos or cpu-sets")?;
    }
    if editing && auto {
        return Err("use --layout for noninteractive playback".into());
    }
    let stride = arg("--stride")
        .map(|s| s.to_string_lossy().parse::<u32>())
        .transpose()?
        .unwrap_or(1)
        .clamp(1, 32);
    let limit = arg("--frames")
        .map(|s| s.to_string_lossy().parse::<usize>())
        .transpose()?
        .or(forest_trial.then_some(960));
    // Keep two Graph slots for streaming. Pace Vulkan FIFO at the presenter
    // so the next draw can be recorded while the previous present retires.
    let mut window_config = WindowRendererConfig::new(2usize.try_into()?);
    if has("--present-mode") {
        window_config.presentation.present_mode = arg("--present-mode")
            .ok_or("missing --present-mode value")?
            .to_string_lossy()
            .parse()?;
    } else if has("--no-vsync") {
        window_config.presentation.present_mode =
            sashiko_renderer_pbr::core::PresentMode::Immediate;
    }
    let max_fps = if has("--max-fps") {
        Some(
            arg("--max-fps")
                .ok_or("missing --max-fps value")?
                .to_string_lossy()
                .parse()?,
        )
    } else {
        None
    };
    #[cfg(feature = "capture")]
    if inspection || arg("--shot").is_some() {
        window_config.capture = Some(sashiko_renderer_pbr::CapturePlane::DisplayColor);
    }
    #[cfg(feature = "visual-qa")]
    if driver.is_some() {
        window_config.capture = Some(sashiko_renderer_pbr::CapturePlane::Quality);
    }
    let backend = if has("--vulkan") {
        window_config.presentation.max_frames = 1;
        RuntimeConfig::Vulkan(sashiko_renderer_pbr::core::runtime::VulkanConfig {
            window_ray_query: reconstruction.ddgi != scene::Lighting::Off,
            ..Default::default()
        })
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    if has("--present-frames") {
        window_config.presentation.max_frames =
            match arg("--present-frames").as_deref().and_then(|v| v.to_str()) {
                Some("1") => 1,
                Some("2") => 2,
                _ => return Err("--present-frames expects 1 or 2".into()),
            };
    }
    #[cfg(feature = "capture")]
    if !inspection {
        println!(
            "XInput slot 0 connected: {}",
            sashiko::window::poll_gamepad(0).is_some()
        );
    }
    let controls = controls::controls();
    #[cfg(all(feature = "qa", feature = "capture"))]
    let controls = if inspection {
        let mut c = controls;
        c.suspend_devices();
        c
    } else {
        controls
    };
    let extent = match (has("--small"), has("--4k")) {
        (false, false) => [1920, 1080],
        (true, false) => [1280, 720],
        (false, true) => [3840, 2160],
        (true, true) => return Err("--small conflicts with --4k".into()),
    };
    #[cfg(feature = "visual-qa")]
    let extent = driver.as_ref().map_or(extent, |d| d.extent());
    #[cfg(feature = "visual-qa")]
    let retained = driver.as_mut().and_then(|d| d.host.take());
    #[cfg(not(feature = "visual-qa"))]
    let retained = None;
    let mut host = match retained {
        Some(host) => host,
        None => WindowHost::open(
            "残響の谷    /    ECHOES OF THE VALLEY",
            extent,
            controls,
            Duration::from_secs(20),
        )?,
    };
    host.set_max_fps(max_fps);
    let native = host.window();
    let size: [u32; 2] = native.inner_size().into();
    use crate::streaming::Streams;
    #[cfg(not(feature = "capture"))]
    let streams = Streams::new();
    #[cfg(feature = "capture")]
    let streams = if has("--stream-tight") {
        Streams::constrained(scene::TIGHT_GPU)
    } else {
        Streams::new()
    };
    #[cfg(feature = "capture")]
    let report_path = arg("--stream-report").map(PathBuf::from);
    #[cfg(feature = "capture")]
    let stress = has("--stream-stress");
    #[cfg(feature = "capture")]
    {
        let delay = arg("--stream-delay-ms")
            .map(|s| s.to_string_lossy().parse::<u64>())
            .transpose()?
            .unwrap_or(0);
        if delay > 1000 || has("--stream-delay-ms") && arg("--stream-delay-ms").is_none() {
            return Err("--stream-delay-ms expects 0..1000".into());
        }
        if has("--stream-tight") && !stress {
            return Err("--stream-tight requires --stream-stress".into());
        }
        if stress && (auto || custom || limit.is_none()) {
            return Err("--stream-stress needs --frames and the default title scene".into());
        }
        if report_path.is_none()
            && (stress || delay != 0 || has("--stream-fail-once") || has("--stream-report"))
        {
            return Err("stream checks require --stream-report FILE".into());
        }
        streams
            .diagnostics
            .configure(delay, has("--stream-fail-once"));
    }
    let initial_weather = crate::weather::Playback::parse(args)?;
    #[cfg(feature = "visual-qa")]
    let initial_weather = match &driver {
        Some(driver) => driver.weather(),
        None => initial_weather,
    };
    let mut game = Game::with_weather(
        Progress::default(),
        streams.clone(),
        initial_weather.unwrap_or_default(),
    );
    crate::install_world(&mut game, &root)?;
    if custom {
        let slot = layout.as_ref().ok_or("layout needs a directory")?;
        game.world
            .set_layout(crate::valley::Layout::personal(slot, game.world.layout())?)?;
    }
    #[cfg(feature = "capture")]
    if forest_tour && (auto || editing || inspection || stress || limit.is_none()) {
        return Err("--forest-tour needs --frames and no other playback or editor".into());
    }
    let mut pilot = auto.then(|| Tour::from_args(&mut game)).transpose()?;
    if let Some(p) = &mut pilot {
        let skip = arg("--skip")
            .map(|s| s.to_string_lossy().parse::<usize>())
            .transpose()?
            .unwrap_or(0);
        for _ in 0..skip {
            let i = p.step(&game)?;
            while !game.tick(i) {
                std::thread::yield_now();
            }
        }
    } else if !forest_tour {
        for _ in 0..12 {
            while !game.tick(Default::default()) {
                std::thread::yield_now();
            }
        }
        game.frame_title();
    }
    #[cfg(feature = "capture")]
    if forest_tour {
        stream_check::forest_view(&mut game, 0);
    }
    #[cfg(feature = "editor")]
    let editor =
        editing.then(|| editor::Editor::new(layout.expect("editor uses disk saves"), &mut game));
    #[cfg(all(feature = "editor", feature = "capture"))]
    let editor = editor.map(|mut editor| {
        if has("--sculpt-preview") {
            use controls::Act::*;
            for action in [Terrain, Scale, Rotate, Confirm, Confirm, Confirm] {
                editor.tick(
                    &mut game,
                    &controls::Command {
                        tool: Some(action),
                        ..Default::default()
                    },
                );
            }
        }
        editor
    });
    #[cfg(feature = "capture")]
    if has("--look-up") {
        game.view.forward = (game.view.forward + sashiko::math::Vec3::Y * 0.67).normalize_or_zero();
    }
    let camera = game
        .view
        .view(ViewId(0), size, VERTICAL_FOV, [0.08, 1350.])?;
    let two_pass_occlusion = technique == Technique::ForwardPlus && !has("--no-occlusion");
    #[cfg(feature = "visual-qa")]
    let two_pass_occlusion = match &driver {
        Some(driver) => driver.occlusion()?,
        None => two_pass_occlusion,
    };
    let config = sashiko_renderer_pbr::pipeline::StandardConfig {
        technique,
        two_pass_occlusion,
        ..sashiko_renderer_pbr::pipeline::StandardConfig::new(camera.extent)
    };
    #[cfg(feature = "capture")]
    let config = sashiko_renderer_pbr::pipeline::StandardConfig {
        depth_prepass: config.depth_prepass && !has("--no-depth-prepass"),
        two_pass_occlusion: config.two_pass_occlusion && !has("--no-depth-prepass"),
        front_to_back: config.front_to_back && !has("--no-z-sort"),
        batch_instances: config.batch_instances && !has("--no-instance-batching"),
        ..config
    };
    let (view, renderer) = scene::View::open(
        &root,
        &game,
        jobs,
        #[cfg(feature = "review")]
        None,
        #[cfg(feature = "review")]
        None,
        native.clone(),
        backend,
        window_config,
        camera,
        config,
        &reconstruction,
        scene::Post::open(
            &root,
            arg("--post-quality").as_deref(),
            has("--no-post") || reconstruction.ddgi_view.is_some(),
        )?,
        has("--clear-sky"),
        !has("--no-vfx") && !forest_tour,
        arg("--world")
            .as_deref()
            .map(|s| s.to_str().ok_or("invalid --world"))
            .transpose()?,
    )?;
    let menu = Menu {
        #[cfg(feature = "editor")]
        editor,
        page: if auto || editing || forest_tour {
            Page::Play
        } else {
            Page::Title
        },
        from: Page::Title,
        row: 0,
        pad: false,
        settings: val,
        applied_cpu: Default::default(),
        has_save,
    };
    let live_audio = || {
        if has("--mute") {
            None
        } else {
            audio::Music::open(val.volume, &root)
                .map_err(|e| eprintln!("audio: {e}"))
                .ok()
        }
    };
    #[cfg(all(feature = "qa", feature = "capture"))]
    let (sound, media) = if has("--visual-qa") {
        (None, None)
    } else if data.is_none() {
        let (sound, renderer) = if has("--mute") {
            (None, None)
        } else {
            let (music, renderer) = audio::Music::prepare(val.volume, &root)?;
            (Some(music), Some(renderer))
        };
        (sound, Some(inspection::Stream::new(renderer)))
    } else {
        (live_audio(), None)
    };
    #[cfg(not(all(feature = "qa", feature = "capture")))]
    let sound = live_audio();
    let mut session = Session {
        #[cfg(feature = "visual-qa")]
        quality: None,
        budget: reconstruction.budget,
        native,
        renderer,
        view,
        hud: hud::Hud::new(Path::new(&root))?,
        menu,
        frame_thread: Default::default(),
        profile_data,
        initial_weather,
        #[cfg(all(feature = "qa", feature = "capture"))]
        media,
        sound,
        size,
        grabbed: false,
        app: App::new(game, hz()),
        #[cfg(feature = "memory-profiling")]
        baseline: None,
        #[cfg(feature = "memory-profiling")]
        last_presented: Snapshot::default(),
        #[cfg(feature = "memory-profiling")]
        upload_bytes: 0,
        #[cfg(feature = "memory-profiling")]
        peak_upload_bytes: 0,
        #[cfg(feature = "memory-profiling")]
        upload_frames: 0,
        #[cfg(feature = "memory-profiling")]
        memory_start: arg("--memory-start")
            .map(|v| v.to_string_lossy().parse::<u64>())
            .transpose()?
            .unwrap_or(120)
            .max(1),
        quit: false,
        pilot,
        pending_input: Pending::new(Importance::Required),
        stride,
        frames: 0,
        timings: Vec::with_capacity(36000),
        #[cfg(feature = "capture")]
        cpu: Default::default(),
        #[cfg(feature = "capture")]
        worst: Default::default(),
        #[cfg(feature = "capture")]
        resize_check: has("--check-resize").then_some(0),
        #[cfg(feature = "capture")]
        stress: stress.then(stream_check::Reversals::default),
        #[cfg(feature = "capture")]
        forest_tour,
        #[cfg(feature = "capture")]
        profile: None,
        #[cfg(feature = "capture")]
        cpu_window: None,
        #[cfg(feature = "frame-profiling")]
        trace: None,
        #[cfg(feature = "frame-profiling")]
        stall: arg("--profile-stall-at")
            .map(|n| n.to_string_lossy().parse())
            .transpose()?,
        #[cfg(feature = "capture")]
        encode: None,
        #[cfg(feature = "capture")]
        shot: arg("--shot").map(|path| {
            (
                path.into(),
                arg("--at")
                    .and_then(|s| s.to_string_lossy().parse().ok())
                    .unwrap_or(1),
            )
        }),
    };
    if session.budget.is_some() {
        session.renderer.set_graph_profiling(true)?;
    }
    #[cfg(feature = "capture")]
    if has("--gpu-profile") || has("--gpu-passes") {
        let count = limit.ok_or("GPU profiling requires --frames")?;
        session.profile = Some(gpu::Profile::start(
            &mut session.renderer,
            count,
            has("--gpu-passes"),
        )?);
    }
    session.menu.applied_cpu = session.frame_thread.set(val.frame_thread)?.applied;
    #[cfg(all(feature = "qa", feature = "capture"))]
    if inspection {
        #[cfg(feature = "visual-qa")]
        if let Some(driver) = driver {
            let result = driver.run(host, &mut session, &root);
            let controller = session.quality.take();
            return driver.complete(controller, result.and(close_inspection(session)));
        }
        let result = inspection::run(host, &mut session, data.as_deref());
        close_inspection(session)?;
        return result;
    }
    #[cfg(feature = "frame-profiling")]
    let trace_path = arg("--frame-profile").map(PathBuf::from);
    #[cfg(feature = "frame-profiling")]
    if trace_path.is_some() {
        session.trace = Some(sashiko::profiling::FrameProfiler::start(
            &mut session.renderer,
            limit.ok_or("missing frame count")?,
        )?);
    }
    #[cfg(feature = "tracy")]
    let capture = tracy_capture::begin()?;
    #[cfg(feature = "capture")]
    if has("--cpu-times") {
        let skip = arg("--profile-warmup")
            .map(|v| v.to_string_lossy().parse())
            .transpose()?
            .unwrap_or(0);
        session.cpu_window = Some(gpu::CpuWindow::new(
            skip,
            limit.ok_or("CPU timing requires --frames")?,
        )?);
    }
    let result = host.run(&mut session, limit, Duration::from_secs(55));
    #[cfg(feature = "capture")]
    let frame_thread = session.frame_thread.status();
    session
        .frame_thread
        .set(sashiko::FrameThreadPolicy::System)?;
    #[cfg(feature = "tracy")]
    tracy_capture::end(capture)?;
    #[cfg(feature = "capture")]
    if session.worst.1 != 0 {
        let (interval, n, [update, stream, draw]) = session.worst;
        println!(
            "longest frame {n} {interval:?} simulation {update:?} scene/audio {stream:?} draw/present {draw:?}"
        );
    }
    #[cfg(feature = "memory-profiling")]
    if let Some(base) = session.baseline {
        println!(
            "frame {}..last presentation {:?}",
            session.memory_start,
            session.last_presented.since(base)
        );
        println!(
            "event loop exit {:?}",
            Snapshot::now().since(session.last_presented)
        );
        println!(
            "scene inline upload bytes {} total, {} peak over {} recorded frames",
            session.upload_bytes, session.peak_upload_bytes, session.upload_frames
        );
        // Native heap counters may allocate. Sample once, after the last
        // frame observation and before streaming or scene teardown.
        println!(
            "renderer memory {}",
            sashiko::profiling::renderer_memory(session.renderer.runtime_info())?
        );
    }
    #[cfg(feature = "capture")]
    if let Some(sound) = &session.sound {
        sound.report();
    }
    session.cursor(false)?;
    result?;
    #[cfg(feature = "frame-profiling")]
    if let (Some(trace), Some(path)) = (session.trace.take(), trace_path) {
        trace.finish(&mut session.renderer)?.write(&path)?;
    }
    #[cfg(feature = "capture")]
    if let Some(file) = arg("--frame-intervals") {
        serde_json::to_writer(std::fs::File::create_new(file)?, &session.timings)?;
    }
    #[cfg(feature = "capture")]
    if let (Some(window), Some(path)) = (session.cpu_window.take(), arg("--cpu-times")) {
        window.write(
            std::fs::File::create_new(path)?,
            frame_thread,
            requested,
            participants,
        )?;
    }
    #[cfg(feature = "capture")]
    if let Some(profile) = session.profile.take() {
        println!(
            "final render resolution {:?} to {:?}",
            session.renderer.render_extent(),
            session.size
        );
        profile.report(session.frames as usize)?;
    }
    #[cfg(feature = "capture")]
    session.finish_capture()?;
    #[cfg(feature = "capture")]
    let complete = session.view.complete(&session.app.game, &session.menu);
    session.view.drain(&mut session.renderer)?;
    #[cfg(feature = "capture")]
    session.view.report();
    if let Some(budget) = &session.budget {
        budget.report();
    }
    let mut rt = session.renderer.into_runtime()?;
    session.view.close(&mut rt)?;
    validation(rt)?;
    #[cfg(feature = "capture")]
    if has("--check-camp") && !complete {
        return Err("camp region assets did not finish streaming".into());
    }
    #[cfg(feature = "capture")]
    if session.resize_check.is_some_and(|x| x != 3) {
        return Err("both resizes must complete".into());
    }
    println!(
        "{} frames, {} ticks, progress {:?}, position {:?}",
        session.frames, session.app.game.clock, session.app.game.progress, session.app.game.player
    );
    if limit.is_none()
        && let Some(p) = session.pilot
    {
        p.finish(&session.app.game)?;
    }
    let skip = 120.min(session.timings.len() / 3);
    let samples = &mut session.timings[skip..];
    println!(
        "{} x {}, {} terrain installs",
        session.size[0], session.size[1], session.app.game.world.published
    );
    if samples.len() >= 5400 {
        for (i, part) in samples.chunks_mut(1800).enumerate() {
            print!("interval {} ", i + 1);
            report(part);
        }
    }
    report(samples);
    #[cfg(feature = "capture")]
    if let Some(path) = report_path {
        let at_exit = streams.usage().reserved;
        let audio = session.sound.is_some();
        let mut summary = serde_json::json!({
            "backend": if has("--vulkan") { "vulkan" } else { "d3d12" },
            "size": session.size,
            "frames": session.frames,
            "ticks": session.app.game.clock,
            "progress": session.app.game.progress,
            "audio": audio,
            "restarts": session.stress.map_or(0, |r| r.count()),
            "ready": complete,
            "before_simulation_drop": at_exit,
            "presentation": stream_check::timings(samples),
        });
        drop(session.sound);
        drop(session.app);
        stream_check::finish(&path, streams, &mut summary)?;
        if has("--stream-tight") && summary["pool"]["deferred"] == 0 {
            return Err("tight streaming test did not exercise backpressure".into());
        }
        if !audio && !has("--mute") {
            return Err("stream check requested sound but the audio device was unavailable".into());
        }
    }
    Ok(())
}

#[cfg(feature = "tracy")]
mod tracy_capture;
