//! Separate Windows host for authoring. Uses the game's streams, collision
//! and display path, without ticking the adventure or opening a save slot.
use super::*;
use echoes_of_the_valley::valley::{self, Layout, world};
use sashiko::{
    asset::{Digest, world::Layers},
    authoring::review::Viewpoint,
    math::Vec3,
    space::OrbitView,
    window::{KeyCode, WindowControls},
};
use sashiko_renderer::{CapturePlane, pipeline::CameraView};
use serde::Deserialize;
use serde_json::json;
use std::{collections::VecDeque, fs, io::BufWriter};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    base: PathBuf,
    candidate: Option<PathBuf>,
    output: PathBuf,
    viewpoint: Viewpoint,
    #[serde(default)]
    shots: VecDeque<Shot>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shot {
    viewpoint: Viewpoint,
    after: bool,
}

struct Version {
    revision: Digest,
    layout: Layout,
    layers: Layers,
}
impl Version {
    fn read(path: &Path) -> Result<Self> {
        let (revision, layout, layers) = world::snapshot(path)?;
        Ok(Self {
            revision,
            layout,
            layers,
        })
    }
}

#[derive(Default)]
struct Controls3d {
    axes: [bool; 11],
    drag: bool,
    look: [f32; 2],
    zoom: f32,
    reset: bool,
    toggle: bool,
    compare: bool,
    capture: bool,
    finish: bool,
    quit: bool,
}
impl WindowControls for Controls3d {
    fn key(&mut self, key: KeyCode, pressed: bool) {
        use KeyCode::*;
        let axis = [
            KeyA, KeyD, KeyQ, KeyE, KeyS, KeyW, ArrowLeft, ArrowRight, ArrowDown, ArrowUp,
            ShiftLeft,
        ];
        if let Some(i) = axis.iter().position(|&k| k == key) {
            self.axes[i] = pressed;
        } else if pressed {
            match key {
                KeyT => self.toggle = true,
                Tab => self.compare = true,
                Home => self.reset = true,
                Space | Enter => {
                    self.capture = true;
                    self.finish = key == Enter;
                }
                Escape => self.quit = true,
                _ => {}
            }
        }
    }
    fn focus_lost(&mut self) {
        self.axes.fill(false);
        self.drag = false;
        self.look = [0.; 2];
    }
    fn mouse_button(&mut self, button: u16, pressed: bool) {
        if button == 2 {
            self.drag = pressed;
        }
    }
    fn mouse_motion(&mut self, [x, y]: [f64; 2]) {
        if self.drag {
            self.look[0] += x as f32 * 0.003;
            self.look[1] -= y as f32 * 0.003;
        }
    }
    fn mouse_wheel(&mut self, wheel: sashiko::input::Wheel) {
        self.zoom -= wheel.lines.y() * 3. + wheel.pixels.y() * 0.03;
    }
    fn quit_requested(&self) -> bool {
        self.quit
    }
}

impl Controls3d {
    fn fly(&mut self, p: &mut Viewpoint, seconds: f32) {
        let axis = |i: usize| f32::from(self.axes[i + 1] as u8) - f32::from(self.axes[i] as u8);
        let step = seconds * if self.axes[10] { 52. } else { 10. };
        p.fly(
            [axis(0) * step, axis(2) * step, axis(4) * step],
            [
                self.look[0] + axis(6) * seconds * 1.4,
                self.look[1] + axis(8) * seconds * 1.4,
            ],
        );
        self.look = [0.; 2];
        p.eye[0] = p.eye[0].clamp(-249., 249.);
        p.eye[2] = p.eye[2].clamp(-249., 249.);
        p.eye[1] = p.eye[1].clamp(-20., 230.);
        p.fov_y = (p.fov_y + std::mem::take(&mut self.zoom)).clamp(15., 110.);
        if std::mem::take(&mut self.toggle) {
            p.terrain_only = !p.terrain_only;
        }
    }
}

fn camera(p: Viewpoint) -> Result<CameraView> {
    orbit(p).view(ViewId(0), p.extent, p.fov_y, [0.25, 1350.])
}
fn orbit(p: Viewpoint) -> OrbitView {
    OrbitView {
        eye: Vec3::from_array(p.eye),
        forward: Vec3::from_array(p.forward()),
    }
}
fn check(p: Viewpoint) -> Result<()> {
    p.validate()?;
    if !valley::in_bounds(valley::id(Vec3::from_array(p.eye))) {
        return Err("viewpoint outside the valley".into());
    }
    Ok(())
}

struct Viewer {
    native: Arc<NativeWindow>,
    renderer: WindowRenderer,
    view: scene::View,
    game: Game,
    menu: Menu,
    base: Version,
    candidate: Option<Version>,
    request: Request,
    pose: Viewpoint,
    after: bool,
    batch: bool,
    written: usize,
    ready: u8,
    title: Option<[bool; 4]>,
    serial: u64,
    requested: bool,
    inflight: Option<u64>,
    changed: Instant,
    backend: &'static str,
}

impl Viewer {
    fn switch(&mut self, after: bool) -> Result<()> {
        if after != self.after {
            let version = if after {
                self.candidate.as_ref().ok_or("no comparison world")?
            } else {
                &self.base
            };
            self.game.world.set_layout(version.layout.clone())?;
            self.after = after;
            self.invalidate();
        }
        Ok(())
    }
    fn invalidate(&mut self) {
        self.serial += 1;
        self.ready = 0;
        self.changed = Instant::now();
    }
    fn next(&mut self, input: &mut Controls3d) -> Result<()> {
        if let Some(shot) = self.request.shots.pop_front() {
            self.switch(shot.after)?;
            self.pose = shot.viewpoint;
            self.requested = true;
            self.invalidate();
        } else if self.batch || input.finish {
            input.quit = true;
        }
        Ok(())
    }

    fn title(&mut self) {
        let flags = [
            self.pose.terrain_only,
            self.after,
            self.ready >= 2,
            self.requested,
        ];
        if self.title != Some(flags) {
            self.title = Some(flags);
            let version = if self.after { "変更後" } else { "基準" };
            let layer = if self.pose.terrain_only {
                "地形"
            } else {
                "景観"
            };
            let status = if self.ready < 2 {
                "読込中"
            } else if self.requested {
                "撮影中"
            } else {
                "準備完了"
            };
            let keys = if self.candidate.is_some() {
                "Tab 変更前後   Esc 戻る"
            } else {
                "Space 撮影   Enter 撮影して戻る"
            };
            self.native.set_title(&format!("残響の谷    {version} ・ {layer}   {status}    |    WASD 移動   QE 高さ   右ドラッグ 見回す   T 地形   {keys}"));
        }
    }

    /// Do not advance the pose, streaming state, or revision between accepting
    /// a color+depth request and constructing its selection map.
    fn receive(&mut self, input: &mut Controls3d) -> Result<bool> {
        let Some(expected) = self.inflight else {
            return Ok(false);
        };
        let Some(image) = self.renderer.take_capture()? else {
            return Ok(true);
        };
        self.inflight = None;
        if expected != self.serial || image.tag != expected || image.extent != self.pose.extent {
            // Resize kept an old result alive. Discard it and settle again.
            return Ok(false);
        }
        let (extent, depth) = image.scene_depth.ok_or("missing same-frame scene depth")?;
        if extent != image.extent {
            return Err("review requires native-resolution depth".into());
        }
        let camera = camera(self.pose)?;
        let map = self.view.selection(&self.game, camera, depth)?;
        let version = if self.after {
            self.candidate.as_ref().ok_or("missing candidate")?
        } else {
            &self.base
        };
        // The request owns a fresh private output directory. Publish the
        // manifest last. An open reader of a PNG on Windows must not prevent
        // completing the shot by holding a parent directory rename open.
        let dir = self.request.output.join(format!("{:04}", self.written));
        fs::create_dir(&dir)?;
        let mut rgba = image.bytes.to_vec();
        write_png(&dir.join("color.png"), extent, &mut rgba)?;
        map.write(BufWriter::new(fs::File::create(dir.join("selection.bin"))?))?;
        let cell = valley::id(self.game.player);
        let manifest = json!({
            "format":1,"frame":expected,"revision":version.revision,"after":self.after,
            "viewpoint":self.pose,"clip_from_world":camera.camera.clip_from_world(),
            "viewport":[0,0,extent[0],extent[1]],"focus_cell":[cell.x,cell.z],
            "grid":world::grid(),"placements":version.layers.placements,"exposure_ev":-13,
            "backend":self.backend,
        });
        let pending = dir.join("frame.json.tmp");
        fs::write(&pending, serde_json::to_vec_pretty(&manifest)?)?;
        fs::rename(pending, dir.join("frame.json"))?;
        self.written += 1;
        self.requested = false;
        self.next(input)?;
        Ok(false)
    }
}

impl WindowGame<Controls3d> for Viewer {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        if self.batch && !size.contains(&0) && size != self.request.viewpoint.extent {
            return Err("comparison viewport changed during capture".into());
        }
        self.invalidate();
        self.pose.extent = size;
        self.view.drain(&mut self.renderer)?;
        self.renderer.resize(size, self.view.assets())?;
        if !size.contains(&0) {
            self.renderer.set_camera(camera(self.pose)?.camera);
        }
        Ok(())
    }
    fn update(&mut self, input: &mut Controls3d, elapsed: Duration) -> Result<()> {
        if self.receive(input)? {
            return Ok(());
        }
        if !self.batch && !self.requested {
            let old = self.pose;
            if std::mem::take(&mut input.reset) {
                self.pose = Viewpoint {
                    extent: self.pose.extent,
                    ..self.request.viewpoint
                };
            }
            input.fly(&mut self.pose, elapsed.as_secs_f32().min(0.1));
            if old != self.pose {
                self.invalidate();
            }
            if std::mem::take(&mut input.compare) && self.candidate.is_some() {
                self.switch(!self.after)?;
            }
            if std::mem::take(&mut input.capture) {
                if self.candidate.is_some() {
                    input.quit |= input.finish;
                } else {
                    check(self.pose)?;
                    self.requested = true;
                    self.invalidate();
                }
            }
        }
        self.game.view = orbit(self.pose);
        self.game.clock = self.pose.tick;
        self.game.player = Vec3::new(self.pose.eye[0], 0., self.pose.eye[2]);
        self.game.world.update(self.game.player, self.game.clock);
        let view = camera(self.pose)?.camera;
        if self.ready == 0 {
            // A restored view or version must not inherit the previous
            // viewpoint's vegetation LOD history, even for resident blocks.
            self.renderer.cut_camera(view)?;
        } else {
            self.renderer.set_camera(view);
        }
        let state = self
            .view
            .review
            .as_mut()
            .ok_or("review pipeline is not active")?;
        state.terrain_only = self.pose.terrain_only;
        state.fov_y = self.pose.fov_y;
        state.after = self.after;
        self.view.sync(
            &self.game,
            &mut self.menu,
            &mut self.renderer,
            self.pose.extent[1],
        )?;
        // The terrain morph counter decreases after building a draw. Require
        // another stable draw with zero morph before allowing the readback.
        self.ready = if self.view.settled(&self.game, &self.menu) {
            self.ready.saturating_add(1)
        } else {
            0
        };
        if self.requested && self.changed.elapsed() > Duration::from_secs(55) {
            return Err("detailed terrain or assets did not become ready".into());
        }
        self.title();
        Ok(())
    }

    fn draw(&mut self) -> Result<Presentation> {
        let draw = |frame: &mut sashiko_renderer::Frame<'_>| {
            self.view.draw(frame, None, &self.game, &self.menu)
        };
        let outcome = if self.requested
            && self.ready >= 2
            && self.inflight.is_none()
            && self.renderer.capture_available()
        {
            let result = self.renderer.draw_with_capture(
                self.serial,
                CapturePlane::DisplayAndDepth,
                draw,
            )?;
            if !self.renderer.capture_available() {
                self.inflight = Some(self.serial);
            }
            result
        } else {
            self.renderer.draw(draw)?
        };
        Ok(match outcome {
            PresentOutcome::Presented { .. } => Presentation::Presented(Instant::now()),
            PresentOutcome::RecreateRequired => Presentation::Resize,
            _ => {
                self.view.retry_transfer(&self.game, &mut self.renderer)?;
                Presentation::Retry
            }
        })
    }
    fn presented(&mut self, interval: Duration) {
        self.view.pace(interval);
    }
}

pub(super) fn run(assets: &Path, file: &Path, vulkan: bool) -> Result<()> {
    let request: Request = serde_json::from_slice(&fs::read(file)?)?;
    let base = Version::read(&request.base)?;
    let candidate = request
        .candidate
        .as_deref()
        .map(Version::read)
        .transpose()?;
    let pose = request.viewpoint;
    check(pose)?;
    for shot in &request.shots {
        check(shot.viewpoint)?;
        if shot.viewpoint.extent != pose.extent || shot.after && candidate.is_none() {
            return Err("invalid comparison sequence".into());
        }
    }
    let count = request.shots.len();
    fs::create_dir(&request.output)?;
    let mut game = Game::new(Progress::default());
    game.world.set_layout(base.layout.clone())?;
    let mut host = WindowHost::open(
        "Sashiko   /   残響の谷   読込中",
        pose.extent,
        Controls3d::default(),
        Duration::from_secs(20),
    )?;
    let native = host.window();
    if count > 0 {
        native.set_resizable(false);
    }
    let mut config = WindowRendererConfig::new(2usize.try_into()?);
    let backend = if vulkan {
        config.presentation.max_frames = 1;
        RuntimeConfig::Vulkan(Default::default())
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    // Fixed exposure and FXAA: no jitter, history, moving actors or overlays.
    let comparison = candidate.as_ref().unwrap_or(&base);
    let (mut view, mut renderer) = scene::View::open(
        assets,
        &base.layout,
        Some(&comparison.layout),
        native.clone(),
        backend,
        config,
        camera(pose)?,
        &super::resolution::Settings {
            fxaa: true,
            ..Default::default()
        },
        scene::Post::open(assets, None, true)?,
        false,
        false,
        None,
    )?;
    renderer.prepare_capture(view.assets(), true)?;
    let mut viewer = Viewer {
        native,
        view,
        renderer,
        game,
        base,
        candidate,
        request,
        pose,
        menu: Menu {
            #[cfg(feature = "editor")]
            editor: None,
            page: Page::Play,
            from: Page::Play,
            row: 0,
            pad: false,
            settings: Settings::default(),
            has_save: false,
        },
        ready: 0,
        after: false,
        batch: count > 0,
        written: 0,
        title: None,
        serial: 1,
        requested: false,
        inflight: None,
        changed: Instant::now(),
        backend: if vulkan { "vulkan" } else { "d3d12" },
    };
    viewer.next(host.input())?;
    let result = host.run(&mut viewer, None, Duration::from_secs(60));
    viewer.view.drain(&mut viewer.renderer)?;
    let mut runtime = viewer.renderer.into_runtime()?;
    viewer.view.close(&mut runtime)?;
    validation(runtime)?;
    result?;
    if viewer.written < count {
        return Err("incomplete review capture".into());
    }
    Ok(())
}
