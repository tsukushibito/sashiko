//! Separate Windows host for authoring. Uses the game's streams, collision
//! and display path, without ticking the adventure or opening a save slot.
use super::*;
pub(super) mod benchmark;
pub(crate) mod studio;
use crate::valley::{self, Layout, world};
use sashiko::{
    asset::{Digest, world::Layers},
    math::Vec3,
    space::OrbitView,
    window::{KeyCode, WindowControls},
};
use sashiko_renderer_pbr::{CapturePlane, view::CameraView};
use sashiko_world_review_core::{RenderRequest as Request, Viewpoint};
use serde_json::json;
use std::{fs, io::BufWriter};

#[derive(Default)]
pub(crate) struct Options {
    pub technique: sashiko_renderer_pbr::techniques::Technique,
    pub no_occlusion: bool,
    pub vulkan: bool,
    pub froxel: Option<sashiko_renderer_pbr::passes::froxel::FroxelSettings>,
    pub clear_sky: bool,
    pub virtual_lod_bias: Option<i8>,
    pub shadows: super::shadows::ShadowOptions,
}

struct Version {
    revision: Digest,
    layout: Layout,
    layers: Layers,
}
impl Version {
    fn read(path: &Path, assets: &Path) -> Result<Self> {
        let (revision, layout, layers) = world::snapshot(path, assets)?;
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewerMode {
    Review,
    Studio,
    Benchmark,
}

struct Viewer {
    mode: ViewerMode,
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
    stable_frames: u8,
    camera_cut: bool,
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
        self.camera_cut = true;
        self.moved();
    }

    // Moving restarts the countdown for a still image, but a smooth
    // flight should keep the previous volumetric samples for reprojection.
    fn moved(&mut self) {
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
            self.ready >= self.stable_frames,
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
            let status = if self.ready < self.stable_frames {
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
        let (map, generated) = self.view.selection(&self.game, camera, depth)?;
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
            "grid":world::grid(),"placements":version.layers.placements,"exposure_ev":super::scene::FIXED_EV,
            "generated":generated,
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
        if self.mode == ViewerMode::Review && !self.batch && !self.requested {
            let old = self.pose;
            if std::mem::take(&mut input.reset) {
                self.camera_cut = true;
                self.pose = Viewpoint {
                    extent: self.pose.extent,
                    ..self.request.viewpoint
                };
            }
            input.fly(&mut self.pose, elapsed.as_secs_f32().min(0.1));
            if old != self.pose {
                self.moved();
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
        let camera = camera(self.pose)?;
        let view = camera.camera;
        // A restored view must not inherit the previous vegetation LOD.
        // Start each requested still at the same sampling phase regardless
        // of how many frames were spent waiting for terrain and assets.
        if std::mem::take(&mut self.camera_cut) || (self.requested && self.ready == 0) {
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
        state.after = self.after;
        self.view
            .sync(&self.game, &mut self.menu, &mut self.renderer, camera)?;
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
        if self.mode == ViewerMode::Review {
            self.title();
        }
        Ok(())
    }

    fn draw(&mut self) -> Result<Presentation> {
        self.render(None, None)
    }
    fn presented(&mut self, interval: Duration) {
        self.view.pace(interval);
    }
}
impl Viewer {
    fn render(
        &mut self,
        surface: Option<(
            &sashiko_world_review_tools::studio::Desk,
            &mut sashiko_world_review_tools::desktop::Textures,
        )>,
        snapshot: Option<u64>,
    ) -> Result<Presentation> {
        let draw = |frame: &mut sashiko_renderer_pbr::Frame<'_>| {
            if surface.as_ref().is_none_or(|(d, _)| d.scene().visible) {
                self.view.draw(frame, None, &self.game, &self.menu)?;
            }
            if let Some((desk, textures)) = surface {
                textures.draw(frame, desk)?;
            }
            Ok(())
        };
        let outcome = if let Some(tag) = snapshot {
            self.renderer
                .draw_with_capture(tag, CapturePlane::DisplayColor, draw)?
        } else if self.requested
            && self.ready >= self.stable_frames
            && self.inflight.is_none()
            && self.renderer.capture_available()
        {
            let result = self.renderer.draw_with_capture(
                self.serial,
                if self.mode == ViewerMode::Studio {
                    CapturePlane::SceneColorAndDepth
                } else {
                    CapturePlane::DisplayAndDepth
                },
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
    fn close(mut self) -> Result<()> {
        self.view.drain(&mut self.renderer)?;
        let mut runtime = self.renderer.into_runtime()?;
        self.view.close(&mut runtime)?;
        validation(runtime)
    }

    fn open(
        assets: &Path,
        request: Request,
        options: Options,
        native: Arc<NativeWindow>,
        mode: ViewerMode,
    ) -> Result<Self> {
        let studio = mode == ViewerMode::Studio;
        let Options {
            technique,
            no_occlusion,
            vulkan,
            froxel,
            clear_sky,
            virtual_lod_bias,
            shadows,
        } = options;
        let mut base = Version::read(&request.base, assets)?;
        let mut candidate = request
            .candidate
            .as_deref()
            .map(|root| Version::read(root, assets))
            .transpose()?;
        let pose = request.viewpoint;
        check(pose)?;
        if !pose.overhead && pose.layer != sashiko_world_review_core::ReviewLayer::Surface {
            let reference = base.layers.biomes.clone().ok_or("missing biome map")?;
            for version in std::iter::once(&mut base).chain(candidate.iter_mut()) {
                let landscape = Arc::make_mut(
                    version
                        .layout
                        .landscape
                        .as_mut()
                        .ok_or("missing landscape")?,
                );
                landscape.visualize(sashiko_world_review_core::landscape::Colors::new(
                    &landscape.map,
                    &reference,
                    pose.layer,
                    crate::valley::world::TERRAIN_RULES,
                    landscape.routes.as_deref(),
                )?)?;
            }
        }
        for shot in &request.shots {
            check(shot.viewpoint)?;
            if shot.viewpoint.extent != pose.extent
                || shot.viewpoint.layer != pose.layer
                || shot.viewpoint.overhead
                || shot.after && candidate.is_none()
            {
                return Err("invalid comparison sequence".into());
            }
        }
        let count = request.shots.len();
        // A benchmark can replay the exact same request for multiple
        // presets. Only the still capture path owns an output directory.
        if mode == ViewerMode::Review {
            fs::create_dir(&request.output)?;
        }
        let mut game = Game::new(Progress::default());
        if let Some(plan) =
            crate::weather::Playback::parse(&std::env::args_os().collect::<Vec<_>>())?
        {
            game.weather = crate::weather::ValleyWeather::new(plan);
        }
        game.world.set_layout(base.layout.clone())?;
        if count > 0 {
            native.set_resizable(false);
        }
        let mut config = WindowRendererConfig::new(2usize.try_into()?);
        // Both the scene size and readback requirements are known before
        // loading the world. Reconfiguring either later duplicates its working set.
        config.scene_extent = studio.then_some(pose.extent);
        config.capture = match mode {
            ViewerMode::Benchmark => None,
            ViewerMode::Review => Some(CapturePlane::DisplayAndDepth),
            ViewerMode::Studio => Some(CapturePlane::SceneColorAndDepth),
        };
        let backend = if vulkan {
            config.presentation.max_frames = 1;
            RuntimeConfig::Vulkan(Default::default())
        } else {
            RuntimeConfig::D3D12(Default::default())
        };
        // Fixed exposure and FXAA. Only optional volumetric history advances.
        let comparison = candidate.as_ref().unwrap_or(&base);
        let mut output = camera(pose)?;
        if studio {
            output.extent = native.inner_size().into();
        }
        let (view, renderer) = scene::View::open(
            assets,
            &game,
            None,
            Some(&comparison.layout),
            config.scene_extent,
            native.clone(),
            backend,
            config,
            output,
            sashiko_renderer_pbr::pipeline::StandardConfig {
                technique,
                two_pass_occlusion: technique == Technique::ForwardPlus && !no_occlusion,
                ..sashiko_renderer_pbr::pipeline::StandardConfig::new(output.extent)
            },
            &super::resolution::Settings {
                // A single static trace scene cannot represent both revisions.
                ddgi: scene::Lighting::Off,
                virtual_lod_bias,
                froxel,
                shadows,
                fxaa: true,
                ..Default::default()
            },
            scene::Post::open(assets, None, true)?,
            clear_sky,
            false,
            None,
        )?;
        Ok(Viewer {
            mode,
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
                applied_cpu: Default::default(),
                has_save: false,
            },
            ready: 0,
            camera_cut: true,
            // Wait for the stochastic froxel samples to converge after the
            // terrain settles. The timed route has its own continuous warmup.
            stable_frames: if froxel.is_some_and(|s| s.history_enabled()) {
                16
            } else {
                2
            },
            after: false,
            batch: count > 0,
            written: 0,
            title: None,
            serial: 1,
            requested: false,
            inflight: None,
            changed: Instant::now(),
            backend: if vulkan { "vulkan" } else { "d3d12" },
        })
    }
}

pub(crate) fn run(assets: &Path, request: Request, options: Options) -> Result<()> {
    let count = request.shots.len();
    let mut host = WindowHost::open(
        "Sashiko   /   残響の谷   読込中",
        request.viewpoint.extent,
        Controls3d::default(),
        Duration::from_secs(20),
    )?;
    let mut viewer = Viewer::open(assets, request, options, host.window(), ViewerMode::Review)?;
    viewer.next(host.input())?;
    let result = host.run(&mut viewer, None, Duration::from_secs(60));
    let written = viewer.written;
    viewer.close()?;
    result?;
    if written < count {
        return Err("incomplete review capture".into());
    }
    Ok(())
}
