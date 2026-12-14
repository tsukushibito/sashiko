//! Windows viewer. The same resident assets are used for every mode.
mod hud;
mod scene;
mod stage;

use super::{
    Result,
    lab::{Bank, Lab, Mode},
};
use sashiko::window::{KeyCode, Presentation, WindowControls, WindowGame, WindowHost};
#[cfg(feature = "memory-profiling")]
use sashiko_renderer::core::measurement::Snapshot;
use sashiko_renderer::{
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
    fn focus_lost(&mut self) {
        self.drag = false;
    }
    fn quit_requested(&self) -> bool {
        self.quit
    }
}

const SPEED: [f64; 4] = [0.25, 0.5, 1., 2.];

struct Player<'a> {
    lab: Lab<'a>,
    speed: usize,
    pending: f64,
    paused: bool,
    bones: bool,
    yaw: f32,
    pitch: f32,
}

impl Player<'_> {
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
                if let Some(t) = &mut self.lab.trial {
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
                self.pitch = 0.;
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
    capture: bool,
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
        for key in std::mem::take(&mut input.commands).into_iter().flatten() {
            p.command(key)?;
        }
        let [x, y] = std::mem::take(&mut input.delta);
        p.yaw += x;
        p.pitch = (p.pitch + y).clamp(-0.11, 0.74);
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
                p.lab.step()?;
            }
        } else if !p.paused {
            p.pending += elapsed.as_secs_f64().min(0.2) * SPEED[p.speed] * 60.;
            while p.pending >= 1. {
                p.lab.step()?;
                p.pending -= 1.;
            }
        }
        let view = stage::view(p, self.size)?;
        self.renderer.set_camera(view.camera);
        self.scene.update(p, view)?;
        Ok(())
    }

    fn draw(&mut self) -> Result<Presentation> {
        let draw = |frame: &mut sashiko_renderer::Frame<'_>| self.scene.draw(frame, &self.player);
        #[cfg(feature = "capture")]
        let result = if self.capture && self.frames == 0 {
            self.renderer.draw_with_capture(
                0,
                sashiko_renderer::CapturePlane::DisplayColor,
                draw,
            )?
        } else {
            self.renderer.draw(draw)?
        };
        #[cfg(not(feature = "capture"))]
        let result = self.renderer.draw(draw)?;
        Ok(match result {
            PresentOutcome::Presented { .. } => Presentation::Presented(Instant::now()),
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

pub fn run(bank: &Bank) -> Result<()> {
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
        speed: 2,
        pending: 0.,
        paused: has("--frame"),
        bones: has("--bones"),
        yaw: 0.,
        pitch: 0.,
    };
    player.lab.plant = !has("--raw");
    let index = number("--clip")?.unwrap_or(if mode == Mode::Target { 1 } else { 2 });
    player.choose(
        mode,
        index.checked_sub(1).ok_or("clip must be 1, 2 or 3")?,
        has("--wall"),
    )?;
    if let Some(t) = number("--frame")? {
        player.seek(t as u64)?;
    }
    #[cfg(not(feature = "capture"))]
    if has("--shot") {
        return Err("--shot requires the capture feature".into());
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
    let (scene, renderer) = scene::Scene::new(bank, window, backend, stage::view(&player, size)?)?;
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
        capture: has("--shot"),
    };
    #[cfg(feature = "capture")]
    if session.capture {
        session.renderer.prepare_capture(session.scene.assets())?;
    }
    let limit = number("--frames")?
        .or_else(|| has("--shot").then_some(3))
        .or_else(|| has("--exercise").then_some(660));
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
    #[cfg(feature = "capture")]
    if let Some(path) = value("--shot") {
        save(&mut session.renderer, path.as_ref())?;
    }
    let mut runtime = session.renderer.into_runtime()?;
    session.scene.close(&mut runtime)?;
    validation(runtime)?;
    println!("{} frames presented", session.frames);
    Ok(())
}

#[cfg(feature = "capture")]
fn save(renderer: &mut WindowRenderer, path: &std::path::Path) -> Result<()> {
    if !renderer.wait_idle(Duration::from_secs(15))? {
        return Err("readback timed out".into());
    }
    let shot = renderer.take_capture()?.ok_or("missing readback")?;
    let mut bytes = shot.bytes.to_vec();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        for c in &mut pixel[..3] {
            let x = *c as f32 / 255.;
            *c = (255.
                * if x < 0.0031308 {
                    x * 12.92
                } else {
                    1.055 * x.powf(1. / 2.4) - 0.055
                })
            .round() as u8;
        }
        pixel[3] = 255;
    }
    let mut png = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create_new(path)?),
        shot.extent[0],
        shot.extent[1],
    );
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(&bytes)?;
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
