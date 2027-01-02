//! Windows viewer. The same resident assets are used for every mode.
#[cfg(feature = "capture")]
mod capture;
mod hud;
mod models;
mod scene;
mod stage;

use super::{
    Result,
    lab::{Bank, Lab, Mode},
};
use sashiko::window::{KeyCode, Presentation, WindowControls, WindowGame, WindowHost};
#[cfg(feature = "memory-profiling")]
use sashiko_renderer_pbr::core::measurement::Snapshot;
use sashiko_renderer_pbr::{
    WindowRenderer,
    core::{
        PresentOutcome,
        runtime::{Runtime, RuntimeConfig},
    },
};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Input {
    commands: [Option<KeyCode>; 16],
    drag: bool,
    delta: [f32; 2],
    wheel: f32,
    quit: bool,
}

impl WindowControls for Input {
    fn key(&mut self, key: KeyCode, pressed: bool) {
        if !pressed {
            return;
        }
        if key == KeyCode::Escape {
            self.quit = true;
        } else if let Some(slot) = self.commands.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(key);
        }
    }
    fn mouse_button(&mut self, button: u16, pressed: bool) {
        if button == 0 {
            self.drag = pressed;
        }
    }
    fn mouse_motion(&mut self, [x, y]: [f64; 2]) {
        if self.drag {
            self.delta[0] += x as f32 * 0.006;
            self.delta[1] += y as f32 * 0.004;
        }
    }
    fn mouse_wheel(&mut self, wheel: sashiko::input::Wheel) {
        self.wheel += wheel.lines.y() + wheel.pixels.y() / 100.;
    }
    fn focus_lost(&mut self) {
        self.drag = false;
    }
    fn quit_requested(&self) -> bool {
        self.quit
    }
}

const SPEED: [f64; 4] = [0.25, 0.5, 1., 2.];
const PREVIEW_PITCH: f32 = 0.12;

#[derive(Clone, Copy)]
enum Light {
    Sun,
    Overcast,
    Evening,
}

const DEFAULT_FOV: f32 = 28.;

struct PreviewOptions<'a> {
    view: Option<[f32; 2]>,
    focus: Option<&'a str>,
    distance: Option<f32>,
    fov: f32,
    light: Option<Light>,
}

impl<'a> PreviewOptions<'a> {
    fn parse(args: &'a [std::ffi::OsString]) -> Result<Self> {
        let model = args.iter().any(|a| a == "--model");
        let value = |key: &str| -> Result<Option<&'a str>> {
            let Some(i) = args.iter().position(|a| a == key) else {
                return Ok(None);
            };
            if !model {
                return Err(format!("{key} requires --model").into());
            }
            let v = args
                .get(i + 1)
                .and_then(|a| a.to_str())
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or_else(|| format!("expected a value for {key}"))?;
            Ok(Some(v))
        };
        let view = if let Some(s) = value("--view")? {
            let (yaw, pitch) = s
                .split_once(',')
                .ok_or("expected --view YAW,PITCH in degrees")?;
            let yaw: f32 = yaw.parse()?;
            let pitch: f32 = pitch.parse()?;
            if !yaw.is_finite() || !(-89.0..=89.).contains(&pitch) {
                return Err("expected finite yaw and pitch between -89 and 89 degrees".into());
            }
            Some([yaw.to_radians(), pitch.to_radians()])
        } else {
            None
        };
        let distance = value("--distance")?.map(str::parse::<f32>).transpose()?;
        if distance.is_some_and(|d| !d.is_finite() || d <= 0.) {
            return Err("expected a positive distance in metres".into());
        }
        let fov = value("--fov")?
            .map(str::parse::<f32>)
            .transpose()?
            .unwrap_or(DEFAULT_FOV);
        if !(1.0..=120.).contains(&fov) {
            return Err("expected a vertical field of view between 1 and 120 degrees".into());
        }
        let light = match value("--light")? {
            None => None,
            Some("sun") => Some(Light::Sun),
            Some("overcast") => Some(Light::Overcast),
            Some("evening") => Some(Light::Evening),
            _ => return Err("expected --light sun, overcast or evening".into()),
        };
        Ok(Self {
            view,
            focus: value("--focus")?,
            distance,
            fov,
            light,
        })
    }
}

struct Player<'a> {
    preview: Option<models::Preview>,
    lab: Lab<'a>,
    speed: usize,
    pending: f64,
    paused: bool,
    bones: bool,
    yaw: f32,
    pitch: f32,
}

impl Player<'_> {
    fn step(&mut self) -> Result<()> {
        if let Some(preview) = &mut self.preview {
            preview.tick += 1;
            return Ok(());
        }
        self.lab.step()
    }

    fn duration(&self) -> u64 {
        self.preview
            .as_ref()
            .map_or_else(|| self.lab.duration(), |p| p.duration)
    }

    fn choose(&mut self, mode: Mode, index: usize, wall: bool) -> Result<()> {
        self.pending = 0.;
        if mode != self.lab.mode {
            self.pitch = 0.;
            self.yaw = 0.;
        }
        self.lab.select(mode, index, wall)
    }

    fn command(&mut self, key: KeyCode) -> Result<()> {
        use KeyCode::*;
        if let Some(p) = &mut self.preview {
            match key {
                KeyR => p.tick = 0,
                ArrowLeft | ArrowRight => {
                    self.paused = true;
                    p.tick = if key == ArrowLeft {
                        p.tick.saturating_sub(1)
                    } else {
                        p.tick + 1
                    };
                }
                KeyA | KeyD | Space | Home | KeyS => (),
                _ => return Ok(()),
            }
            if matches!(key, KeyR | ArrowLeft | ArrowRight) {
                return Ok(());
            }
        }
        let (mode, index, wall) = (self.lab.mode, self.lab.index, self.lab.wall);
        match key {
            KeyH => self.choose(Mode::Human, 1, false)?,
            KeyQ => self.choose(Mode::Quadruped, 1, false)?,
            KeyT => self.choose(Mode::Target, 0, false)?,
            Digit1 => self.choose(mode, 0, wall)?,
            Digit2 => self.choose(mode, 1, wall)?,
            Digit3 => self.choose(mode, 2, wall)?,
            KeyR => self.choose(mode, index, wall)?,
            KeyW if mode == Mode::Target && index < 2 => self.choose(mode, index, !wall)?,
            KeyC if mode == Mode::Target => {
                if let Some(t) = &mut self.lab.trial
                    && self.lab.tick < t.end
                {
                    t.warp.cancel();
                }
            }
            KeyF if mode != Mode::Target => {
                self.lab.plant = !self.lab.plant;
                self.seek(self.lab.tick)?;
            }
            Space => self.paused = !self.paused,
            KeyB => self.bones = !self.bones,
            KeyS => self.speed = (self.speed + 1) % SPEED.len(),
            ArrowRight => {
                self.paused = true;
                self.lab.step()?;
            }
            ArrowLeft => {
                self.paused = true;
                self.seek(self.lab.tick.saturating_sub(1))?;
            }
            KeyA => self.yaw -= 0.25,
            KeyD => self.yaw += 0.25,
            Home => {
                self.yaw = 0.;
                self.pitch = if let Some(p) = &mut self.preview {
                    p.focus = None;
                    p.distance = None;
                    PREVIEW_PITCH
                } else {
                    0.
                };
            }
            _ => {}
        }
        Ok(())
    }

    // Replay a bounded take so previous contact anchors are reconstructed.
    fn seek(&mut self, tick: u64) -> Result<()> {
        if tick >= self.lab.duration() {
            return Err("frame outside take".into());
        }
        self.choose(self.lab.mode, self.lab.index, self.lab.wall)?;
        for _ in 0..tick {
            self.lab.step()?;
        }
        Ok(())
    }
}

struct Session<'a> {
    renderer: WindowRenderer,
    scene: scene::Scene,
    player: Player<'a>,
    size: [u32; 2],
    frames: u64,
    exercise: bool,
    #[cfg(feature = "memory-profiling")]
    memory: (Option<Snapshot>, Snapshot),
    #[cfg(feature = "capture")]
    capture: Option<capture::Output>,
}

impl WindowGame<Input> for Session<'_> {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        self.size = size;
        self.renderer.resize(size, self.scene.assets())?;
        Ok(())
    }

    fn update(&mut self, input: &mut Input, elapsed: Duration) -> Result<()> {
        let p = &mut self.player;
        #[cfg(feature = "capture")]
        let fixed = self.capture.is_some();
        #[cfg(not(feature = "capture"))]
        let fixed = false;
        if self.exercise {
            // Deterministic native smoke test including mode switches and blocks.
            let n = self.frames % 660;
            if n.is_multiple_of(60) {
                let scene = (n / 60) as usize;
                let mode = match scene {
                    0..3 => Mode::Human,
                    3..6 => Mode::Quadruped,
                    _ => Mode::Target,
                };
                p.bones = scene % 2 == 1;
                p.choose(mode, scene % 3, scene >= 9)?;
            }
            for _ in 0..3 {
                p.step()?;
            }
        } else if fixed {
            // One sample per successfully presented frame, independent of
            // wall time, live input, readback latency and retries.
            if self.frames > 0 {
                p.step()?;
            }
        } else {
            for key in std::mem::take(&mut input.commands).into_iter().flatten() {
                p.command(key)?;
            }
            let [x, y] = std::mem::take(&mut input.delta);
            p.yaw += x;
            let wheel = std::mem::take(&mut input.wheel);
            if let Some(preview) = &mut p.preview {
                let limit = 89_f32.to_radians();
                p.pitch = (p.pitch + y).clamp(-limit, limit);
                if wheel != 0. {
                    preview.zoom(self.size, wheel);
                }
            } else {
                p.pitch = (p.pitch + y).clamp(-0.11, 0.74);
            }
            if !p.paused {
                p.pending += elapsed.as_secs_f64().min(0.2) * SPEED[p.speed] * 60.;
                while p.pending >= 1. {
                    p.step()?;
                    p.pending -= 1.;
                }
            }
        }
        if let Some(preview) = &mut p.preview {
            preview.sample()?;
        }
        let view = stage::view(p, self.size)?;
        self.renderer.set_camera(view.camera);
        self.scene.update(p, view)?;
        Ok(())
    }

    fn draw(&mut self) -> Result<Presentation> {
        let draw =
            |frame: &mut sashiko_renderer_pbr::Frame<'_>| self.scene.draw(frame, &self.player);
        #[cfg(feature = "capture")]
        let result = if self.capture.is_some() && self.renderer.capture_available() {
            self.renderer.draw_with_capture(
                self.frames,
                sashiko_renderer_pbr::CapturePlane::DisplayColor,
                draw,
            )?
        } else {
            self.renderer.draw(draw)?
        };
        #[cfg(not(feature = "capture"))]
        let result = self.renderer.draw(draw)?;
        Ok(match result {
            PresentOutcome::Presented { .. } => {
                #[cfg(feature = "capture")]
                if let Some(output) = &mut self.capture {
                    output.write(&mut self.renderer, self.frames)?;
                }
                Presentation::Presented(Instant::now())
            }
            PresentOutcome::RecreateRequired => Presentation::Resize,
            _ => Presentation::Retry,
        })
    }

    fn presented(&mut self, _: Duration) {
        self.frames += 1;
        #[cfg(feature = "memory-profiling")]
        {
            self.memory.1 = Snapshot::now();
            if self.frames == if self.exercise { 660 } else { 120 } {
                self.memory.0 = Some(self.memory.1);
            }
        }
    }
}

pub fn run(bank: &Bank, assets: &crate::Resources) -> Result<()> {
    let args = std::env::args_os().collect::<Vec<_>>();
    let has = |s: &str| args.iter().any(|a| a == s);
    let value = |s: &str| args.windows(2).find(|w| w[0] == s).map(|w| &w[1]);
    let number = |key| {
        value(key)
            .map(|s| s.to_string_lossy().parse::<usize>())
            .transpose()
    };
    let mode = if has("--human") {
        Mode::Human
    } else if has("--warp") {
        Mode::Target
    } else {
        Mode::Quadruped
    };
    let mut player = Player {
        lab: Lab::new(bank)?,
        preview: None,
        speed: 2,
        pending: 0.,
        paused: has("--frame") && !has("--sequence"),
        bones: has("--bones"),
        yaw: 0.,
        pitch: 0.,
    };
    player.lab.plant = !has("--raw");
    let model = args.iter().position(|s| s == "--model");
    let folder = model
        .and_then(|i| args.get(i + 1))
        .or_else(|| value("--cooked"));
    let id = model
        .map(|i| {
            args.get(i + 2)
                .and_then(|s| s.to_str())
                .ok_or("expected --model FOLDER ASSET_ID")?
                .parse()
                .map_err(|_| "expected hexadecimal asset ID")
        })
        .transpose()?;
    let folder = folder
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| assets.path("models", "target/animation-lab"));
    let options = PreviewOptions::parse(&args)?;
    let mut models = models::Models::load(bank, assets, &folder, id, number("--clip")?, &options)
        .map_err(|e| format!("{}: {e}. {}", folder.display(), models::COOK))?;
    if model.is_some() {
        if has("--exercise") {
            return Err("exercise requires the Lab characters".into());
        }
        let mut preview = models.preview.take().unwrap();
        [player.yaw, player.pitch] = options.view.unwrap_or([0., PREVIEW_PITCH]);
        preview.tick = number("--frame")?.unwrap_or(0) as u64;
        preview.sample()?;
        player.preview = Some(preview);
    } else {
        let index = number("--clip")?.unwrap_or(if mode == Mode::Target { 1 } else { 2 });
        player.choose(
            mode,
            index.checked_sub(1).ok_or("clip must be 1, 2 or 3")?,
            has("--wall"),
        )?;
        if let Some(t) = number("--frame")? {
            player.seek(t as u64)?;
        }
    }
    let limit = number("--frames")?
        .or_else(|| has("--sequence").then(|| player.duration() as usize))
        .or_else(|| has("--shot").then_some(1))
        .or_else(|| has("--exercise").then_some(660));
    if limit == Some(0) {
        return Err("expected a positive frame count".into());
    }
    if has("--sequence") || has("--shot") {
        if !cfg!(feature = "capture") {
            return Err("--shot and --sequence require the capture feature".into());
        }
        if has("--exercise") || has("--sequence") && has("--shot") {
            return Err("choose one of --shot, --sequence or --exercise".into());
        }
        if has("--shot") && limit != Some(1) {
            return Err("use --sequence to save more than one frame".into());
        }
        if value("--sequence").or(value("--shot")).is_none() {
            return Err("missing capture path".into());
        }
    }
    if has("--check-models") {
        return scene::check(
            bank,
            stage::view(&player, [1440, 810])?,
            models,
            player.preview.as_ref(),
        )
        .map_err(|e| format!("{e}. {}", models::COOK).into());
    }
    let host = WindowHost::open(
        "Sashiko     /     Motion Lab",
        [1440, 810],
        Input::default(),
        Duration::from_secs(15),
    )?;
    let window = host.window();
    let size = window.inner_size().into();
    let backend = if has("--vulkan") {
        RuntimeConfig::Vulkan(Default::default())
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    let (scene, renderer) = scene::Scene::new(
        bank,
        assets,
        window,
        backend,
        stage::view(&player, size)?,
        models,
        player.preview.as_ref(),
    )
    .map_err(|e| format!("{e}. {}", models::COOK))?;
    let mut session = Session {
        scene,
        renderer,
        player,
        size,
        frames: 0,
        exercise: has("--exercise"),
        #[cfg(feature = "memory-profiling")]
        memory: (None, Snapshot::default()),
        #[cfg(feature = "capture")]
        capture: capture::Output::new(value("--shot"), value("--sequence"), size)?,
    };
    #[cfg(feature = "capture")]
    if session.capture.is_some() {
        session
            .renderer
            .prepare_capture(session.scene.assets(), false)?;
    }
    host.run(&mut session, limit, Duration::from_secs(30))?;
    #[cfg(feature = "memory-profiling")]
    if let (Some(start), end) = session.memory {
        let first = if session.exercise { 660 } else { 120 };
        if session.frames > first {
            println!(
                "presentations {first}..{} {:?}",
                session.frames,
                end.since(start)
            );
        }
    }
    let mut runtime = session.renderer.into_runtime()?;
    session.scene.close(&mut runtime)?;
    validation(runtime)?;
    if limit.is_some_and(|n| session.frames != n as u64) {
        return Err("viewer closed before all requested frames were presented".into());
    }
    println!("{} frames presented", session.frames);
    Ok(())
}

fn validation(runtime: Runtime) -> Result<()> {
    let strict = cfg!(feature = "development-validation");
    if let Some(vk) = runtime.as_vulkan() {
        let monitor = vk.validation_monitor();
        drop(runtime);
        let r = monitor.report();
        if !r.is_clean()
            || strict
                && (r.core_validation != Some(true) || r.synchronization_validation != Some(true))
        {
            return Err(format!("{r:#?}").into());
        }
    } else if let Some(dx) = runtime.as_d3d12() {
        let monitor = dx.validation_monitor();
        drop(runtime);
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
