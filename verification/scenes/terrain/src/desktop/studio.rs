//! The native editor and its acceptance route use identical input, review,
//! rendering and retirement paths. Only explicit actions write a workspace.
mod check;
mod edit;
mod panel;
mod water;

use super::*;
use controls::Input;
use lab::Brush;
pub(super) use panel::{LIMIT, PAGE, Panel};
use sashiko::environment::{Keyframe, SECOND, Time, water::RainFlux};
use sashiko_world_cook::terrain::TerrainOperation;
use sashiko_world_review_core::terrain::{Candidate, PreparedEdit, TerrainReview};
use std::time::Instant;

const SIZE: [f32; 2] = [1440., 810.];
const HOURS: [u64; 4] = [6 * 60 + 30, 9 * 60 + 45, 16 * 60 + 30, 22 * 60];
// Stored checkpoint indices 0..3 include accelerated drying.
const RAIN: [f32; 7] = [0., 8., 90., 0., 2., 24., 50.];
const RAIN_ORDER: [usize; 7] = [0, 4, 1, 5, 6, 2, 3];
const WIND: [f32; 3] = [0., 3., 9.];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Edit,
    Fly,
    Walk,
    Close,
}
impl Mode {
    fn grounded(self) -> bool {
        matches!(self, Self::Walk | Self::Close)
    }
    fn follow(self, s: &mut Stage) {
        let p = s.feet;
        if self == Self::Close {
            s.lens.eye = Vec3::new(
                p.x(),
                s.ground.detail.height([p.x(), p.z()]).unwrap() + 0.4,
                p.z(),
            );
        } else {
            s.lens.eye = p + Vec3::Y * 1.55;
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Mode(Mode),
    Tool(Brush),
    Style(usize),
    Strength(i8),
    Feather(i8),
    Camera(usize),
    Layer(i32),
    Add,
    Lock,
    Enable,
    Radius(i8),
    Power(i8),
    Seed,
    Erode,
    Review(bool),
    History(bool),
    Publish,
    Reload,
    Light(Light),
    Sun(usize),
    Rain(usize),
    Wind(usize),
    Sound(usize),
    Pause,
    Step,
    Reset,
    StartText,
    Request,
    Copy,
    Part(i32),
    Select,
    Focus,
    Compare(bool),
    Accept,
    Reject(bool),
    Hide,
}

struct Editor {
    review: TerrainReview,
    candidate: Option<Candidate>,
    after: bool,
    part: usize,
    last_request: Option<String>,
    focus: [f32; 2],
    mode: Mode,
    review_tab: bool,
    brush: Brush,
    style: usize,
    strength: f32,
    feather: f32,
    mixture: [u8; 5],
    layer: u64,
    radius: f32,
    power: f32,
    path: Vec<[f32; 2]>,
    aim: Option<[f32; 2]>,
    text: String,
    composition: String,
    typing: bool,
    message: String,
    hour: usize,
    rain: usize,
    wind: usize,
    paused: bool,
    step: bool,
    hidden: bool,
    exit: bool,
    dirty: bool,
    sync: bool,
    light: Light,
    cut: bool,
    refresh: bool,
    last_poll: Instant,
}

pub(super) fn extent(width: u32) -> Result<[u32; 2]> {
    if !(640..=3840).contains(&width) || !width.is_multiple_of(16) {
        return Err("use a multiple of 16 between 640 and 3840 for --width".into());
    }
    Ok([width, width * 9 / 16])
}

pub(super) fn run(
    assets: &Path,
    backend: RuntimeConfig,
    scene: Scene,
    options: &Options,
    workspace: Option<&Path>,
) -> Result<()> {
    let check = options.studio_check.as_deref();
    let folder = if let Some(output) = check {
        std::fs::create_dir(output)?;
        output.join("case")
    } else if let Some(workspace) = workspace {
        workspace.to_owned()
    } else if let Some(user) = &options.profile.user {
        user.join("terrain-review")
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("provide --workspace DIR")?)
            .join("Sashiko")
            .join("terrain-lab")
    };
    let mut policy = sashiko::window::FrameThread::default();
    let status = policy.set(serde_json::from_value(serde_json::json!(
        &options.profile.frame_thread
    ))?)?;
    if let Some(reason) = status.fallback {
        eprintln!("Frame thread: {reason}");
    }
    let review = TerrainReview::open(&folder, || options.document())?;
    eprintln!("Terrain Lab • {}", review.folder().display());
    let mut editor = Editor::new(review, Light::for_scene(scene));
    if options.ground_style.is_some() {
        editor.brush = Brush::Grass;
        editor.message =
            "草地を観察    J  見本全景    F1〜F5  足元    Tab  パネルを隠す".to_owned();
    }
    let extent = extent(options.width)?;
    let (mut host, mut renderer, mut stage) = open(
        assets,
        backend,
        scene,
        extent,
        false,
        options,
        Some(editor.review.cook().clone()),
    )?;
    let restored = editor.resume(&mut stage);
    editor.report(restored, check.is_some())?;
    if options.night {
        editor.hour = HOURS.len() - 1;
        editor.rain = 0;
        editor.refresh = true;
    }
    if options.downpour {
        editor.rain = 2;
        editor.refresh = true;
        editor.paused = false;
    }
    stage.env = editor.climate()?;
    let incoming = editor.inbox();
    editor.report(incoming, check.is_some())?;
    let mut scripted = check.map(check::Workflow::new);
    let mut frame = 0;
    while !editor.exit {
        let start = Instant::now();
        host.pump(Duration::ZERO);
        if host.closed() {
            break;
        }
        frame += 1;
        let window = host.window();
        let input = host.input();
        if let Some(test) = &mut scripted {
            test.before(frame, input, &mut editor, &stage)?;
            test.rollback(frame, &mut editor, &mut stage, &mut renderer)?;
        }
        let was_typing = input.typing;
        editor.input(input, &mut stage, &mut renderer, scripted.is_some())?;
        if editor.exit {
            break;
        }
        if was_typing != editor.typing {
            input.typing = editor.typing;
            input.moves.fill(false);
            window.set_ime_allowed(editor.typing);
            if editor.typing {
                use winit::dpi::{PhysicalPosition, PhysicalSize};
                let scale = extent[0] as f32 / SIZE[0];
                window.set_ime_cursor_area(
                    PhysicalPosition::new(1112. * scale, 248. * scale),
                    PhysicalSize::new(220., 24.),
                );
            }
        }
        editor.update(&mut stage, &mut renderer, scripted.is_some())?;
        if let Some(test) = &mut scripted {
            test.after(frame, &editor, &stage, start.elapsed())?;
        }
        let output = scripted
            .as_ref()
            .and_then(|t| t.capture(frame, options.all_frames));
        let res = support::present(
            &mut host,
            &mut renderer,
            &mut stage,
            frame,
            output.as_ref().map(|_| CapturePlane::DisplayColor),
            |_, capture| {
                capture::save_png(
                    output.as_deref().ok_or("unexpected editor capture")?,
                    capture,
                )
            },
        );
        if host.closed() && scripted.is_none() {
            break;
        }
        res?;
        if let Some(test) = &scripted {
            if test.finished(frame) {
                break;
            }
        } else {
            // Avoid advancing the fixed 60 Hz input and rain loop at the
            // monitor refresh rate on a high-refresh presentation surface.
            let delay = Duration::from_secs_f64(1. / 60.).saturating_sub(start.elapsed());
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
        }
    }
    if let Some(test) = scripted {
        test.finish(frame, &editor)?;
    }
    stage.finish(renderer)
}

impl Stage {
    fn install_edit(
        &mut self,
        renderer: &mut WindowRenderer,
        edit: PreparedEdit<'_>,
    ) -> Result<()> {
        self.replace_with(renderer, edit.cook().clone(), || {
            edit.commit()?;
            Ok(())
        })
    }
}

impl Editor {
    fn new(review: TerrainReview, light: Light) -> Self {
        let layer = review.cook().document().layers.last().map_or(0, |l| l.id);
        let last_request = review.data().requests.keys().next_back().cloned();
        Self {
            review,
            layer,
            candidate: None,
            part: 0,
            last_request,
            after: false,
            focus: [-6., 0.],
            mode: Mode::Edit,
            review_tab: false,
            brush: Brush::Raise,
            style: 0,
            strength: 1.,
            feather: 0.5,
            mixture: [0; 5],
            radius: 2.4,
            power: 0.5,
            path: Vec::with_capacity(256),
            aim: None,
            text: String::new(),
            composition: String::new(),
            typing: false,
            message: "地表をドラッグして編集  ・  右ドラッグで視点移動".to_owned(),
            hour: 1,
            rain: 0,
            wind: 1,
            paused: false,
            step: false,
            hidden: false,
            exit: false,
            dirty: true,
            sync: false,
            light,
            cut: false,
            refresh: true,
            last_poll: Instant::now(),
        }
    }
    fn climate(&self) -> Result<Environment> {
        Ok(Environment::new(
            Default::default(),
            [Keyframe {
                at: 0,
                weather: lab::weather(RAIN[self.rain], WIND[self.wind]),
            }],
        )?)
    }
    fn update(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        scripted: bool,
    ) -> Result<()> {
        if self.sync {
            let showing = if self.after {
                self.candidate.as_ref().map(Candidate::cook)
            } else {
                None
            }
            .unwrap_or_else(|| self.review.cook());
            self.sync = false;
            if s.cook.document() != showing.document()
                && let Err(err) = s.replace(renderer, showing.clone())
            {
                // A proposal cannot be adopted until it was displayed.
                // Return to the committed bed after a failed preview.
                self.sync = self.after;
                self.after = false;
                self.candidate = None;
                self.report(Err(err), scripted)?;
            }
            if self.mode.grounded() {
                s.feet = s.ground.feet([s.feet.x(), s.feet.z()])?;
                self.mode.follow(s);
            }
            self.refresh = true;
            let layers = &self.review.cook().document().layers;
            if !layers.iter().any(|l| l.id == self.layer) {
                self.layer = layers.last().map_or(0, |l| l.id);
            }
        }
        if self.light != s.light {
            if self.light != Light::Ibl && s.probes.is_none() {
                if WindowProbes::supported(renderer)? {
                    let rays = s.cover.rays(&s.ground);
                    if !renderer.wait_idle(WAIT)? {
                        return Err("waiting for DDGI geometry".into());
                    }
                    s.trace(renderer, rays)?;
                } else {
                    self.light = Light::Ibl;
                    self.message = "この GPU では DDGI を利用できません".to_owned();
                }
            }
            s.light = self.light;
            if let Some(p) = &mut s.probes {
                p.cut();
            }
            self.refresh = true;
            self.cut = true;
        }
        if self.cut {
            renderer.cut_camera(s.lens.view(s.extent)?)?;
            self.cut = false;
        }
        let advance = !self.paused || self.step;
        if advance || self.refresh {
            let dt = u64::from(advance);
            let water = &mut s.weather.water;
            s.snapshot = s.env.snapshot(Time {
                solar: HOURS[self.hour] * 60 * SECOND,
                weather: water.time() + dt * u64::from(lab::STEP) * SECOND,
                wind: s.snapshot.time.wind + dt * SECOND / 60,
            });
            if advance && self.rain == 3 {
                water.step(RainFlux {
                    rain_mm_h: 0.,
                    evaporation_mm_h: 1600.,
                })?;
            } else {
                water.advance(&s.snapshot)?;
            }
            s.simulate(renderer, advance)?;
        } else {
            // Pausing leaves the water, impacts, audio gains and wind unchanged.
            // DDGI can still converge while comparing the same wet surface.
            renderer.set_camera(s.lens.view(s.extent)?);
            s.tick += 1;
        }
        self.refresh = false;
        self.step = false;
        if self.brush == Brush::Grass
            && let Some(pos) = self.aim
        {
            let values = s.maps.composition(pos);
            self.dirty |= self.mixture != values;
            self.mixture = values;
        }
        let panel = s.panel.as_mut().ok_or("no editor panel")?;
        panel.update(self, s.lens, &s.ground.detail, &s.weather.sound, renderer)?;
        self.dirty = false;
        Ok(())
    }
}
