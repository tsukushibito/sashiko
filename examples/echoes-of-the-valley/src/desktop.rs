use crate::tour::Tour;
use echoes_of_the_valley::{Game, Progress};
use sashiko::{
    App,
    save::{SaveData, SaveSlot, user_directory},
    window::{CursorGrabMode, NativeWindow, Presentation, WindowGame, WindowHost},
};
use sashiko_renderer::{
    WindowRenderer, WindowRendererConfig,
    core::{PresentOutcome, runtime::RuntimeConfig},
    pipeline::{PipelineResult as Result, ViewId},
};
use serde::{Deserialize, Serialize};
use std::{
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
mod audio;
mod controls;
#[cfg(feature = "editor")]
mod editor;
mod geometry;
mod hud;
mod scene;
#[cfg(feature = "capture")]
mod stream_check;
const VERTICAL_FOV: f32 = 58.;
use controls::{Command, Controls};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Title,
    Confirm,
    Play,
    Pause,
    Help,
    Options,
    Defeat,
    End,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Settings {
    volume: u8,
    sensitivity: u8,
    high: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 6,
            sensitivity: 5,
            high: false,
        }
    }
}
impl SaveData for Settings {
    const VERSION: u32 = 1;
    fn validate(&self) -> std::io::Result<()> {
        if self.volume > 10 || !(1..=10).contains(&self.sensitivity) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}
#[cfg(feature = "memory-profiling")]
use sashiko_renderer::core::measurement::{CountingAllocator, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Continue,
    New,
    Erase,
    Help,
    Options,
    Exit,
    Back,
    Volume,
    Sensitivity,
    Quality,
    Resume,
    Retry,
    Title,
}
impl Item {
    fn label(self) -> &'static str {
        use Item::*;
        match self {
            Continue => "つづきから",
            New => "はじめから",
            Erase => "記録を消して始める",
            Help => "操作方法",
            Options => "設定",
            Exit => "終了",
            Back => "戻る",
            Volume => "音量",
            Sensitivity => "視点感度",
            Quality => "描画品質",
            Resume => "探索に戻る",
            Retry => "記録地点から",
            Title => "タイトルへ",
        }
    }
}
struct Menu {
    #[cfg(feature = "editor")]
    editor: Option<editor::Editor>,
    page: Page,
    from: Page,
    row: usize,
    pad: bool,
    settings: Settings,
    has_save: bool,
}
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
    fn show(&mut self, page: Page) {
        self.page = page;
        self.row = 0;
    }
    fn items(&self) -> &'static [Item] {
        use Item::*;
        match self.page {
            Page::Title if self.has_save => &[Continue, New, Help, Options, Exit],
            Page::Title => &[New, Help, Options, Exit],
            Page::Confirm => &[Back, Erase],
            Page::Options => &[Volume, Sensitivity, Quality, Back],
            Page::Pause => &[Resume, Help, Options, Retry, Title],
            Page::Defeat => &[Retry, Title],
            Page::Help | Page::End => &[Back],
            Page::Play => &[],
        }
    }
}
struct Session {
    native: Arc<NativeWindow>,
    renderer: WindowRenderer,
    view: scene::View,
    hud: hud::Hud,
    menu: Menu,
    app: App<Game>,
    size: [u32; 2],
    grabbed: bool,
    save: SaveSlot,
    settings: SaveSlot,
    sound: Option<audio::Music>,
    pilot: Option<Tour>,
    deferred: Option<echoes_of_the_valley::Input>,
    stride: u32,
    #[cfg(feature = "memory-profiling")]
    baseline: Option<Snapshot>,
    #[cfg(feature = "memory-profiling")]
    last_presented: Snapshot,
    #[cfg(feature = "memory-profiling")]
    memory_start: u64,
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
    profile: Option<sashiko::profiling::WindowTimings>,
    #[cfg(feature = "capture")]
    resize_check: Option<u8>,
    #[cfg(feature = "capture")]
    stress: Option<stream_check::Reversals>,
    frames: u64,
}
fn hz() -> NonZeroU32 {
    NonZeroU32::new(60).unwrap()
}
impl Session {
    fn start(&mut self, new: bool) -> Result<()> {
        let progress = if new {
            self.save
                .update(|p: &mut Progress| *p = Progress::default())?
        } else {
            self.save.read()?
        };
        self.restart(progress)
    }

    fn restart(&mut self, progress: Progress) -> Result<()> {
        let mut game = Game::with_streams(progress, self.app.game.world.streams().clone());
        game.world
            .set_layout(self.app.game.world.layout().clone())?;
        #[cfg(feature = "editor")]
        if let Some(editor) = &mut self.menu.editor {
            editor.active = false;
        }
        self.deferred = None;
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
        Ok(())
    }
    fn command(&mut self, c: Command) -> Result<()> {
        let m = &mut self.menu;
        if m.page == Page::Play {
            if c.pause {
                self.deferred = None;
                m.show(Page::Pause);
                return Ok(());
            }
            let g = &mut self.app.game;
            #[cfg(feature = "editor")]
            if let Some(e) = &mut m.editor {
                let prior = e.active;
                if e.tick(g, &c) {
                    self.deferred = None;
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
            let mut input = c.input;
            if let Some(previous) = self.deferred.take() {
                // Held axes follow the latest sample. Keep edges and relative
                // mouse travel until the terrain publication tick can advance.
                input.look[0] += previous.look[0];
                input.look[1] += previous.look[1];
                input.jump |= previous.jump;
                input.dodge |= previous.dodge;
                input.echo |= previous.echo;
                input.use_item |= previous.use_item;
                input.lock |= previous.lock;
            }
            if !g.tick(input) {
                if self.pilot.is_none() {
                    self.deferred = Some(input);
                }
                return Ok(());
            }
            self.view.tick_effects(g, before)?;
            if g.progress != before && self.pilot.is_none() {
                self.save.update(|p: &mut Progress| *p = g.progress)?;
            }
            if g.dead > 0 {
                m.show(Page::Defeat);
            }
            if g.progress.won {
                m.show(Page::End);
            }
            if let Some(s) = &mut self.sound {
                s.play(g);
            }
            return Ok(());
        }
        if c.back || c.pause {
            match m.page {
                Page::Pause => m.show(Page::Play),
                Page::Help | Page::Options => m.show(m.from),
                Page::End | Page::Defeat | Page::Confirm => m.show(Page::Title),
                _ => (),
            }
            return Ok(());
        }
        let n = m.items().len() as i32;
        m.row = (m.row as i32 + c.row).rem_euclid(n) as usize;
        if m.page == Page::Options && m.row < 3 && (c.adjust != 0 || c.select) {
            let delta = if c.adjust == 0 { 1 } else { c.adjust };
            let s = &mut m.settings;
            match m.row {
                0 => s.volume = (s.volume as i32 + delta).clamp(0, 10) as u8,
                1 => s.sensitivity = (s.sensitivity as i32 + delta).clamp(1, 10) as u8,
                _ => s.high = !s.high,
            }
            self.settings.update(|p: &mut Settings| *p = *s)?;
            if let Some(sound) = &mut self.sound {
                sound.volume(s.volume);
            }
        } else if c.select {
            use Item::*;
            match m.items()[m.row] {
                Continue | Retry => self.start(false)?,
                New if m.has_save => m.show(Page::Confirm),
                New | Erase => self.start(true)?,
                Help => {
                    m.from = m.page;
                    m.show(Page::Help);
                }
                Options => {
                    m.from = m.page;
                    m.show(Page::Options);
                }
                Back if matches!(m.page, Page::Options | Page::Help) => m.show(m.from),
                Back | Title => m.show(Page::Title),
                Resume => m.show(Page::Play),
                Exit => self.quit = true,
                Volume | Sensitivity | Quality => (),
            }
        }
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
    fn collect(&mut self) -> Result<()> {
        if let Some(image) = self.renderer.take_capture()? {
            let (path, _) = self.shot.take().unwrap();
            // One bounded diagnostic snapshot. Never encode PNG on the
            // presentation thread. Join the writer and propagate errors at exit.
            let extent = image.extent;
            let mut rgba = image.bytes.to_vec();
            self.encode = Some(
                std::thread::Builder::new()
                    .name("capture PNG".into())
                    .spawn(move || -> std::io::Result<()> {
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
                        png.write_header()?.write_image_data(&rgba)?;
                        Ok(())
                    })?,
            );
        }
        Ok(())
    }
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
        let focus = inputs.devices.focused();
        if !focus && self.menu.page == Page::Play && self.pilot.is_none() {
            self.deferred = None;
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
        let count = if self.stress.is_some() {
            self.reverse()?;
            0
        } else {
            count
        };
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
                self.view.title_effects();
            }
            self.command(cmd)?;
        }
        #[cfg(feature = "capture")]
        let simulated = Instant::now();
        let g = &self.app.game;
        self.renderer.set_camera(
            g.view
                .view(ViewId(0), self.size, VERTICAL_FOV, [0.08, 1350.])?
                .camera,
        );
        self.view
            .sync(g, &mut self.menu, &mut self.renderer, self.size[1])?;
        if let Some(sound) = &mut self.sound
            && let Err(e) = sound.stream(self.menu.focus(g), g.world.streams())
        {
            eprintln!("audio: {e}");
            self.sound = None;
        }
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
        let draw = |frame: &mut sashiko_renderer::Frame<'_>| {
            self.view
                .draw(frame, &mut self.hud, &self.app.game, &self.menu)
        };
        #[cfg(feature = "capture")]
        let outcome = if self.renderer.capture_available()
            && self.shot.as_ref().is_some_and(|(_, n)| *n == self.frames)
        {
            self.renderer.draw_with_capture(
                self.frames,
                sashiko_renderer::CapturePlane::DisplayColor,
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
            profile.poll(&mut self.renderer);
        }
        #[cfg(feature = "capture")]
        {
            self.cpu[2] += start.elapsed();
        }
        Ok(match outcome {
            PresentOutcome::Presented { .. } => Presentation::Presented(Instant::now()),
            PresentOutcome::RecreateRequired => Presentation::Resize,
            _ => {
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
fn validation(rt: sashiko_renderer::core::runtime::Runtime) -> Result<()> {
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
    let root = arg("--assets")
        .map(PathBuf::from)
        .unwrap_or(std::env::current_exe()?.with_file_name("valley"));
    let auto = has("--tour") || has("--replay") || has("--record");
    // The optional editor executable opens the survey camera on double-click.
    let editing = has("--editor")
        || (cfg!(all(feature = "editor", not(feature = "capture"))) && !auto && !has("--layout"));
    if editing && !cfg!(feature = "editor") {
        return Err("build with --features editor to use --editor".into());
    }
    let data = arg("--user")
        .map(PathBuf::from)
        .unwrap_or(user_directory("echoes-of-the-valley")?);
    let layout = SaveSlot::new(data.join("layout"));
    let custom = editing || has("--layout");
    let save = SaveSlot::new(data.join(if custom { "playtest" } else { "journey" }));
    let settings = SaveSlot::new(data.join("options"));
    let val: Settings = settings.read()?;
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
        .transpose()?;
    // Keep two Graph slots for streaming. Pace Vulkan FIFO at the presenter
    // so the next draw can be recorded while the previous present retires.
    let mut window_config = WindowRendererConfig::new(2usize.try_into()?);
    let backend = if has("--vulkan") {
        window_config.presentation.max_frames = 1;
        RuntimeConfig::Vulkan(Default::default())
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
    println!(
        "XInput slot 0 connected: {}",
        sashiko::window::poll_gamepad(0).is_some()
    );
    let host = WindowHost::open(
        "残響の谷    /    ECHOES OF THE VALLEY",
        if has("--small") {
            [1280, 720]
        } else {
            [1920, 1080]
        },
        controls::controls(),
        Duration::from_secs(20),
    )?;
    let native = host.window();
    let size: [u32; 2] = native.inner_size().into();
    use echoes_of_the_valley::streaming::Streams;
    #[cfg(not(feature = "capture"))]
    let streams = Streams::new();
    #[cfg(feature = "capture")]
    let streams = if has("--stream-tight") {
        Streams::constrained()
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
    let mut game = Game::with_streams(Progress::default(), streams.clone());
    if custom {
        game.world.set_layout(layout.read()?)?;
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
    } else {
        for _ in 0..12 {
            while !game.tick(Default::default()) {
                std::thread::yield_now();
            }
        }
        game.view = game.camera_at_title();
    }
    #[cfg(feature = "editor")]
    let editor = editing.then(|| editor::Editor::new(layout, &mut game));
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
    let (view, renderer) = scene::View::open(
        &root,
        native.clone(),
        backend,
        window_config,
        camera,
        has("--fxaa"),
        scene::Post::open(&root, arg("--post-quality").as_deref(), has("--no-post"))?,
        has("--clear-sky"),
        !has("--no-vfx"),
        arg("--world")
            .as_deref()
            .map(|s| s.to_str().ok_or("invalid --world"))
            .transpose()?,
    )?;
    let menu = Menu {
        #[cfg(feature = "editor")]
        editor,
        page: if auto || editing {
            Page::Play
        } else {
            Page::Title
        },
        from: Page::Title,
        row: 0,
        pad: false,
        settings: val,
        has_save: data
            .join(if custom {
                "playtest/data.json"
            } else {
                "journey/data.json"
            })
            .exists(),
    };
    let sound = if has("--mute") {
        None
    } else {
        audio::Music::open(val.volume, &root)
            .map_err(|e| eprintln!("audio: {e}"))
            .ok()
    };
    let mut session = Session {
        native,
        renderer,
        view,
        hud: hud::Hud::new(Path::new(&root))?,
        menu,
        save,
        settings,
        sound,
        size,
        grabbed: false,
        app: App::new(game, hz()),
        #[cfg(feature = "memory-profiling")]
        baseline: None,
        #[cfg(feature = "memory-profiling")]
        last_presented: Snapshot::default(),
        #[cfg(feature = "memory-profiling")]
        memory_start: arg("--memory-start")
            .map(|v| v.to_string_lossy().parse::<u64>())
            .transpose()?
            .unwrap_or(120)
            .max(1),
        quit: false,
        pilot,
        deferred: None,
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
        profile: None,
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
    #[cfg(feature = "capture")]
    if session.shot.is_some() {
        session.renderer.prepare_capture(session.view.assets())?;
    }
    #[cfg(feature = "capture")]
    if has("--gpu-profile") {
        let count = limit.ok_or("--gpu-profile requires --frames")?;
        session.renderer.set_profiling(true)?;
        session.profile = Some(sashiko::profiling::WindowTimings::new(count));
    }
    let result = host.run(&mut session, limit, Duration::from_secs(55));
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
    }
    #[cfg(feature = "capture")]
    if let Some(sound) = &session.sound {
        sound.report();
    }
    session.cursor(false)?;
    result?;
    #[cfg(feature = "capture")]
    if let Some(profile) = session.profile.take() {
        use sashiko_renderer::core::profiling::GpuTiming;
        for (graph, _) in profile.finish(session.frames as usize)? {
            let GpuTiming::Available { elapsed, .. } = graph.gpu else {
                return Err("missing GPU graph time".into());
            };
            println!(
                "gpu_ns {} draws {} cpu_ns {}",
                elapsed.as_nanos(),
                graph.raster_draws,
                (graph.cpu_prepare + graph.cpu_record + graph.cpu_submit + graph.cpu_retire)
                    .as_nanos()
            );
        }
    }
    #[cfg(feature = "capture")]
    if session.shot.is_some() {
        session.renderer.wait_idle(Duration::from_secs(15))?;
        session.collect()?;
        if session.shot.is_some() {
            return Err("missed screen capture".into());
        }
    }
    #[cfg(feature = "capture")]
    if let Some(job) = session.encode.take() {
        job.join().map_err(|_| "capture writer panicked")??;
    }
    #[cfg(feature = "capture")]
    let complete = session.view.complete(&session.app.game, &session.menu);
    session.view.drain(&mut session.renderer)?;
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
