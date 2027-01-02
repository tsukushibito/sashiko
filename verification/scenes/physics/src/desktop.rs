mod hud;
mod view;
#[cfg(feature = "memory-profiling")]
use sashiko_renderer_pbr::core::measurement::Snapshot;

use crate::{Lab, Options, Result, Scene};
use sashiko::{
    math::Vec3,
    space::OrbitView,
    window::{KeyCode, Presentation, WindowControls, WindowGame, WindowHost},
};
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
    keys: [Option<KeyCode>; 16],
    cursor: Option<[f64; 2]>,
    click: Option<[f64; 2]>,
    drag: bool,
    delta: [f32; 2],
    quit: bool,
}
impl WindowControls for Input {
    fn key(&mut self, key: KeyCode, pressed: bool) {
        if pressed && key == KeyCode::Escape {
            self.quit = true;
        } else if pressed && let Some(slot) = self.keys.iter_mut().find(|v| v.is_none()) {
            *slot = Some(key);
        }
    }
    fn cursor_moved(&mut self, point: [f64; 2]) {
        self.cursor = Some(point);
    }
    fn mouse_button(&mut self, button: u16, pressed: bool) {
        if button == 2 {
            self.drag = pressed;
        }
        if button == 0 && pressed {
            self.click = self.cursor;
        }
    }
    fn mouse_motion(&mut self, [x, y]: [f64; 2]) {
        if self.drag {
            self.delta[0] += x as f32 * 0.006;
            self.delta[1] += y as f32 * 0.005;
        }
    }
    fn focus_lost(&mut self) {
        *self = Self::default();
    }
    fn quit_requested(&self) -> bool {
        self.quit
    }
}

const FOV: f32 = 34.;
struct Player {
    lab: Lab,
    paused: bool,
    slow: bool,
    pending: f64,
    yaw: f32,
    pitch: f32,
    zoom: f32,
}
impl Player {
    fn new(lab: Lab) -> Self {
        Self {
            lab,
            paused: false,
            slow: false,
            pending: 0.,
            yaw: 0.,
            pitch: 0.,
            zoom: 1.,
        }
    }
    fn select(&mut self, scene: Scene) -> Result<()> {
        self.lab.select(scene)?;
        self.pending = 0.;
        Ok(())
    }

    fn click(&mut self, size: [u32; 2], point: [f64; 2]) -> Result<()> {
        match hud::hit(size, point) {
            hud::Click::Tab(scene) => self.select(scene)?,
            hud::Click::World => {
                let camera = self.camera(size);
                self.lab.push(camera.eye, ray(camera, size, point))?;
            }
            hud::Click::Ignore => {}
        }
        Ok(())
    }
    fn camera(&self, [w, h]: [u32; 2]) -> OrbitView {
        let (y, distance, angle, elevation) = match self.lab.scene {
            Scene::Stack => (2.5, 17.3, 0.45, 0.33),
            Scene::Domino => (0.43, 17.6, 0.44, 0.58),
            Scene::Rain => (2.65, 21.5, 0.65, 0.58),
            Scene::Cloth => (1.06, 3.32, 0.19, 0.16),
        };
        let (sy, cy) = (angle + self.yaw).sin_cos();
        let (sp, cp) = (elevation + self.pitch).clamp(0.1, 1.5).sin_cos();
        let forward = Vec3::new(-sy * cp, -sp, -cy * cp);
        let d = distance * self.zoom * (1.6 * h as f32 / w as f32).max(1.);
        OrbitView {
            eye: Vec3::Y * y - forward * d,
            forward,
        }
    }

    fn command(&mut self, key: KeyCode) -> Result<()> {
        use KeyCode::*;
        match key {
            KeyL | KeyF | KeyB | KeyD | KeyT | KeyP | KeyA | KeyW | KeyG
                if self.lab.scene == Scene::Cloth =>
            {
                use crate::cloth::Motion;
                let action = &mut self.lab.cloth.action;
                match key {
                    KeyL => action.motion = Motion::Lift,
                    KeyF => action.motion = Motion::Swing,
                    KeyB => action.motion = Motion::Bend,
                    KeyD => action.motion = Motion::Stop,
                    KeyT => action.motion = Motion::Turn,
                    KeyP => action.motion = Motion::Teleport,
                    KeyA => action.motion = Motion::Stance,
                    KeyW => {
                        action.wind = match action.wind {
                            0 => 5,
                            5 => 15,
                            _ => 0,
                        };
                        return Ok(());
                    }
                    KeyG => {
                        action.gusts = !action.gusts;
                        return Ok(());
                    }
                    _ => unreachable!(),
                }
                self.select(Scene::Cloth)?;
            }
            Digit1 | Digit2 | Digit3 | Digit4 | KeyR => {
                let scene = match key {
                    Digit1 => Scene::Stack,
                    Digit2 => Scene::Domino,
                    Digit3 => Scene::Rain,
                    Digit4 => Scene::Cloth,
                    _ => self.lab.scene,
                };
                self.select(scene)?;
            }
            Space => self.paused = !self.paused,
            ArrowRight => {
                self.paused = true;
                self.lab.step()?;
            }
            KeyS => self.slow = !self.slow,
            ArrowUp => self.zoom = (self.zoom * 0.9).max(0.48),
            ArrowDown => self.zoom = (self.zoom / 0.9).min(1.6),
            Home => {
                self.yaw = 0.;
                self.pitch = 0.;
                self.zoom = 1.;
            }
            _ => {}
        }
        Ok(())
    }
}

// Invert the same symmetric perspective used by OrbitView. Cursor units
// and the framebuffer extent are both physical pixels, including on HiDPI.
fn ray(camera: OrbitView, [w, h]: [u32; 2], [x, y]: [f64; 2]) -> Vec3 {
    let right = camera.forward.cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(camera.forward);
    let scale = (FOV.to_radians() * 0.5).tan() / h as f32;
    (camera.forward
        + right * ((2. * x as f32 - w as f32) * scale)
        + up * ((h as f32 - 2. * y as f32) * scale))
        * 80.
}

struct Session {
    renderer: WindowRenderer,
    stage: view::Stage,
    player: Player,
    size: [u32; 2],
    frames: usize,
    fixed: bool,
    stride: usize,
    #[cfg(feature = "capture")]
    sequence: bool,
    #[cfg(feature = "memory-profiling")]
    memory: (Option<Snapshot>, Snapshot),
    #[cfg(feature = "capture")]
    shot: Option<std::path::PathBuf>,
}

#[cfg(feature = "capture")]
impl Session {
    fn save_frame(&mut self) -> Result<()> {
        if let Some(path) = &self.shot {
            let file = if self.sequence {
                path.join(format!("{:05}.png", self.player.lab.tick()))
            } else {
                path.clone()
            };
            save(&mut self.renderer, file)?;
        }
        Ok(())
    }
}

impl WindowGame<Input> for Session {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        self.size = size;
        self.renderer.resize(size, self.stage.assets())?;
        Ok(())
    }
    fn update(&mut self, input: &mut Input, elapsed: Duration) -> Result<()> {
        #[cfg(feature = "capture")]
        if self.sequence && self.frames > 0 {
            self.save_frame()?;
        }
        let p = &mut self.player;
        if self.fixed {
            if self.frames > 0 {
                for _ in 0..self.stride {
                    p.lab.step()?;
                }
            }
        } else {
            for key in std::mem::take(&mut input.keys).into_iter().flatten() {
                p.command(key)?;
            }
            let [dx, dy] = std::mem::take(&mut input.delta);
            p.yaw += dx;
            p.pitch = (p.pitch + dy).clamp(-0.48, 1.17);
            if let Some(point) = input.click.take() {
                p.click(self.size, point)?;
            }
            if !p.paused {
                p.pending += elapsed.as_secs_f64().min(0.15) * if p.slow { 15. } else { 60. };
                while p.pending >= 1. {
                    p.lab.step()?;
                    p.pending -= 1.;
                }
            }
        }
        let view = view::camera(p, self.size)?;
        self.renderer.set_camera(view.camera);
        self.stage.update(&p.lab)
    }

    fn draw(&mut self) -> Result<Presentation> {
        let draw =
            |frame: &mut sashiko_renderer_pbr::Frame<'_>| self.stage.draw(frame, &self.player);
        #[cfg(feature = "capture")]
        let result = if self.shot.is_some() && self.renderer.capture_available() {
            self.renderer.draw_with_capture(
                0,
                sashiko_renderer_pbr::CapturePlane::DisplayColor,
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
            if self.frames == 20 {
                self.memory.0 = Some(self.memory.1);
            }
        }
    }
}

pub fn run(mut lab: Lab, options: Options) -> Result<()> {
    if options.shot.is_some() && !cfg!(feature = "capture") {
        return Err("--shot requires --features capture".into());
    }
    for _ in 0..options.ticks.unwrap_or(0) {
        lab.step()?;
    }
    let limit = options.frames.or(options.shot.as_ref().map(|_| 1));
    if let Some(dir) = &options.shot
        && options.frames.is_some()
    {
        std::fs::create_dir(dir)?;
    }
    let player = Player::new(lab);
    let host = WindowHost::open(
        "Sashiko   /   Physics Lab",
        [1440, 810],
        Input::default(),
        Duration::from_secs(15),
    )?;
    let window = host.window();
    let size = window.inner_size().into();
    let backend = if options.vulkan {
        RuntimeConfig::Vulkan(Default::default())
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    let (stage, renderer) =
        view::Stage::new(window, backend, view::camera(&player, size)?, &player.lab)?;
    let mut session = Session {
        stage,
        renderer,
        player,
        size,
        frames: 0,
        fixed: limit.is_some(),
        stride: options.stride.map_or(1, |n| n.get()),
        #[cfg(feature = "capture")]
        sequence: options.frames.is_some() && options.shot.is_some(),
        #[cfg(feature = "memory-profiling")]
        memory: (None, Snapshot::default()),
        #[cfg(feature = "capture")]
        shot: options.shot,
    };
    #[cfg(feature = "capture")]
    if session.shot.is_some() {
        session
            .renderer
            .prepare_capture(session.stage.assets(), false)?;
    }
    host.run(&mut session, limit, Duration::from_secs(30))?;
    #[cfg(feature = "capture")]
    session.save_frame()?;
    #[cfg(feature = "memory-profiling")]
    if let (Some(start), end) = session.memory
        && session.frames > 20
    {
        println!(
            "presentations 20..{} {:?}",
            session.frames,
            end.since(start)
        );
    }
    let mut runtime = session.renderer.into_runtime()?;
    session.stage.close(&mut runtime)?;
    validation(runtime)?;
    if limit.is_some_and(|n| n != session.frames) {
        return Err("window closed early".into());
    }
    let lab = &session.player.lab;
    if lab.scene == Scene::Cloth {
        println!(
            "presented={} tick={} cloth={:?}",
            session.frames,
            lab.tick(),
            lab.cloth.action.motion
        );
    } else {
        println!(
            "presented={} tick={} hash={:016x}",
            session.frames,
            lab.tick(),
            lab.world.state_hash()
        );
    }
    Ok(())
}

#[cfg(feature = "capture")]
fn save(renderer: &mut WindowRenderer, path: std::path::PathBuf) -> Result<()> {
    if !renderer.wait_idle(Duration::from_secs(15))? {
        return Err("capture timeout".into());
    }
    let shot = renderer.take_capture()?.ok_or("capture missing")?;
    let mut pixels = shot.bytes.to_vec();
    for rgba in pixels.as_chunks_mut::<4>().0 {
        for c in &mut rgba[..3] {
            let x = *c as f32 / 255.;
            let v = if x < 0.0031308 {
                12.92 * x
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            *c = (255. * v).round() as u8;
        }
        rgba[3] = 255;
    }
    let mut png = png::Encoder::new(
        std::fs::File::create_new(path)?,
        shot.extent[0],
        shot.extent[1],
    );
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    let mut writer = png.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn click_step_and_reset() -> Result<()> {
        let mut player = Player::new(Lab::new(Scene::Stack)?);
        let size = [1440, 810];
        let initial = player.lab.world.state_hash();
        player.click(size, [720., 405.])?;
        assert_ne!(player.lab.world.state_hash(), initial);
        player.command(KeyCode::ArrowRight)?;
        assert!(player.paused);
        assert_eq!(player.lab.world.tick(), 1);
        player.click(size, [640., 39.])?;
        assert_eq!(player.lab.scene, Scene::Domino);
        assert_eq!(player.lab.world.tick(), 0);
        player.click(size, [950., 39.])?;
        assert_eq!(player.lab.scene, Scene::Cloth);
        player.command(KeyCode::KeyB)?;
        player.command(KeyCode::KeyW)?;
        player.command(KeyCode::ArrowRight)?;
        assert_eq!(player.lab.cloth.action.motion, crate::cloth::Motion::Bend);
        assert_eq!(player.lab.cloth.action.wind, 5);
        assert_eq!(player.lab.tick(), 1);
        assert_eq!(player.lab.world.tick(), 0);
        player.command(KeyCode::Digit1)?;
        assert_eq!(player.lab.world.state_hash(), initial);
        Ok(())
    }
}
