//! Windows authoring host. Rebuilding the display list and GPU assets are
//! explicit edit boundaries. An idle frame reuses both.
mod editor;
mod fields;
mod geometry;
mod input;
mod meadow;
mod panel;
mod pine;
mod prairie;
mod scene;

use crate::Document;
use crate::studio::Studio;
use clap::{Arg, ArgAction, ArgMatches, Command};
use editor::{Action, Editor, Lighting, Mode};
use input::Input;
use panel::Panel;
use sashiko::window::{NativeWindow, Presentation, WindowGame, WindowHost};
use sashiko_renderer_pbr::{
    WindowRenderer,
    core::{
        PresentOutcome,
        runtime::{Runtime, RuntimeConfig},
    },
};
use sashiko_vegetation_cook::{
    Vec3,
    herb::HerbKind,
    tree::{Bud, LeafNormals, Preset},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{dpi::LogicalSize, event::MouseButton};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Resources {
    shaders: PathBuf,
    canvas: PathBuf,
    materials: PathBuf,
    font: PathBuf,
}

impl Resources {
    fn locate() -> Self {
        if let Some(bundle) = crate::packaged_assets() {
            Self {
                shaders: bundle.join("shaders"),
                canvas: bundle.join("shaders"),
                materials: bundle.join("shaders"),
                font: bundle.join("NotoSansJP-Regular.otf"),
            }
        } else {
            let tool = crate::source_dir();
            let repo = tool.ancestors().nth(2).unwrap();
            let source = repo.join("crates/sashiko-renderer-pbr");
            Self {
                shaders: source.join("standard-shaders"),
                canvas: source.join("canvas-shaders"),
                materials: tool.join("material-shaders"),
                font: repo.join("crates/sashiko-ui/fonts/NotoSansJP-Regular.otf"),
            }
        }
    }
}

pub fn command(base: Command) -> Command {
    let cmd = base
        .arg(
            Arg::new("camera")
                .long("camera")
                .value_parser(["macro", "low", "eye", "top", "near"]),
        )
        .arg(
            Arg::new("prairie")
                .long("prairie")
                .action(ArgAction::SetTrue)
                .help("Walk the hilly grass LOD test course"),
        )
        .arg(
            Arg::new("lod-colors")
                .long("lod-colors")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("gpu-grass")
                .long("gpu-grass")
                .action(ArgAction::SetTrue)
                .help("Preview the game GPU reconstruction (U toggles reference)"),
        )
        .arg(
            Arg::new("fast-route")
                .long("fast-route")
                .requires_all(["benchmark", "prairie"])
                .action(ArgAction::SetTrue),
        )
        .arg(Arg::new("cloud").long("cloud").action(ArgAction::SetTrue))
        .arg(Arg::new("wet").long("wet").action(ArgAction::SetTrue))
        .arg(Arg::new("clean").long("clean").action(ArgAction::SetTrue))
        .arg(
            Arg::new("benchmark")
                .long("benchmark")
                .action(ArgAction::SetTrue),
        )
        .arg(Arg::new("breeze").long("breeze").action(ArgAction::SetTrue))
        .arg(Arg::new("vulkan").long("vulkan").action(ArgAction::SetTrue))
        .arg(
            Arg::new("exercise")
                .long("exercise")
                .action(ArgAction::SetTrue)
                .help("Exercise preview replacement and all render modes"),
        )
        .arg(
            Arg::new("view")
                .long("view")
                .value_parser([
                    "tree", "bare", "skeleton", "light", "normals", "wire", "proxy",
                ])
                .default_value("tree"),
        )
        .arg(
            Arg::new("lighting")
                .long("lighting")
                .value_parser(["day", "front", "side", "back"])
                .default_value("day")
                .help("Preview lighting. The growth sun is unchanged."),
        )
        .arg(
            Arg::new("framing")
                .long("framing")
                .value_parser(pine::Framing::NAMES)
                .default_value("whole"),
        )
        .arg(
            Arg::new("tree")
                .long("tree")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Open a cooked .tree as reference A, keeping the editable preset as B"),
        )
        .arg(
            Arg::new("lod")
                .long("lod")
                .value_parser(["0", "1", "2", "3", "4", "5", "impostor", "auto", "master"])
                .default_value("0"),
        );
    #[cfg(feature = "capture")]
    let cmd = cmd
        .arg(
            Arg::new("photo-samples")
                .long("photo-samples")
                .value_parser(clap::value_parser!(u64).range(2..=256))
                .requires("clean")
                .conflicts_with_all(["exercise", "benchmark", "sequence"])
                .help(
                    "Frozen camera and aperture samples per --shot or --study for akamatsu-master",
                ),
        )
        .arg(
            Arg::new("sequence")
                .long("sequence")
                .value_parser(clap::value_parser!(u32).range(2..=1800))
                .conflicts_with_all(["exercise", "study", "shot", "benchmark"]),
        )
        .arg(
            Arg::new("study")
                .long("study")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["shot", "exercise"])
                .help("Save fixed-light, close-up and LOD comparisons in --out"),
        )
        .arg(
            Arg::new("shot")
                .long("shot")
                .value_parser(clap::value_parser!(PathBuf)),
        );
    cmd
}

#[derive(Default)]
struct Metrics {
    update: Duration,
    triangles: [usize; 6],
    peak: [usize; 6],
    samples: Vec<[f32; 4]>,
}
impl Metrics {
    fn sample(&mut self, renderer: &mut WindowRenderer) {
        use sashiko_renderer_pbr::core::profiling::GpuTiming;
        if let Some(g) = renderer.take_graph_profile()
            && let GpuTiming::Available { elapsed, .. } = g.gpu
        {
            let cpu = g.cpu_prepare + g.cpu_record + g.cpu_submit + g.cpu_retire;
            self.samples.push([
                self.update.as_secs_f32() * 1000.,
                cpu.as_secs_f32() * 1000.,
                elapsed.as_secs_f32() * 1000.,
                g.raster_draws as f32,
            ]);
        }
        self.peak = std::array::from_fn(|i| self.peak[i].max(self.triangles[i]));
    }
    fn report(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        let n = self.samples.len();
        if n == 0 {
            return Err("no completed GPU timestamps".into());
        }
        for (i, label) in ["update ms", "graph CPU ms", "graph GPU ms", "draw calls"]
            .iter()
            .enumerate()
        {
            self.samples.sort_unstable_by(|a, b| a[i].total_cmp(&b[i]));
            println!(
                "{label} ({n}) p50 {:.3} p95 {:.3}",
                self.samples[n / 2][i],
                self.samples[n * 95 / 100][i]
            );
        }
        let runtime = renderer.runtime_info();
        let bytes = if let Some(dx) = runtime.as_d3d12() {
            dx.memory_stats()?.registered_logical_bytes
        } else {
            runtime
                .as_vulkan()
                .unwrap()
                .memory_stats()?
                .registered_logical_bytes
        };
        println!(
            "registered {:.1} MiB, peak CPU mesh triangles by LOD (excludes GPU blades) {:?}",
            bytes as f64 / 1048576.,
            self.peak
        );
        Ok(())
    }
}
struct Session {
    timings: Vec<f32>,
    perf: Metrics,
    benchmark: bool,
    #[cfg(feature = "capture")]
    sequence: Option<(PathBuf, u32, f32, f32)>,
    window: Arc<NativeWindow>,
    size: [u32; 2],
    renderer: WindowRenderer,
    scene: scene::Scene,
    editor: Editor,
    panel: Panel,
    frames: u64,
    elapsed: Duration,
    exercise: bool,
    #[cfg(feature = "capture")]
    shot: Option<(PathBuf, u64)>,
    #[cfg(feature = "capture")]
    study: Vec<Shot>,
    #[cfg(feature = "capture")]
    photo: pine::photo::Exposure,
}

impl Session {
    fn recording(&self) -> bool {
        #[cfg(feature = "capture")]
        {
            self.shot.is_some()
        }
        #[cfg(not(feature = "capture"))]
        {
            false
        }
    }

    fn exercise(&mut self) -> Result<()> {
        let action = if matches!(self.editor.studio.document(), Document::Pine(_)) {
            match self.frames {
                0 => Action::Pin,
                1 => Action::Wind,
                2 => Action::Mode(Mode::Bare),
                3 => Action::Mode(Mode::Tree),
                4 => Action::Cloud,
                5 => Action::Wet,
                6 | 7 => Action::SiteVisible,
                8..=14 => Action::Frame(pine::Framing::ALL[self.frames as usize - 8]),
                15 => Action::Reset,
                16 => Action::Next,
                22..=24 => Action::Frame(pine::Framing::PATCH[self.frames as usize - 22]),
                55 | 65 => Action::Compare,
                76 => Action::Undo,
                _ => return Ok(()),
            }
        } else if matches!(self.editor.studio.document(), Document::Grass(_)) {
            use meadow::Command::*;
            match self.frames {
                0 => Action::Pin,
                1 => Action::Grass(Camera(1)),
                2 => Action::Grass(Wind(3)),
                4 => Action::Grass(Cloud),
                6 => Action::Grass(Diagnostic(2)),
                8 => Action::Grass(Diagnostic(0)),
                11 => Action::Grass(Preset(0)),
                15 => Action::Mode(Mode::Skeleton),
                18 => Action::Mode(Mode::Wire),
                21 => Action::Mode(Mode::Tree),
                22 => Action::Next,
                24 => Action::Undo,
                26 => Action::Redo,
                28 => Action::Grass(Preset(1)),
                31 => Action::Grass(Blossom),
                34 => Action::Grass(Promote),
                38 => Action::Grass(Preset(4)),
                42 => Action::Grass(Wind(1)),
                45 => Action::Compare,
                48 => Action::Compare,
                53 => Action::Grass(Camera(3)),
                54 => Action::Grass(Ground),
                56 => Action::Grass(Ground),
                58 => Action::Grass(Tab(4)),
                60 => Action::Grass(Tab(5)),
                64 => Action::Grass(Tab(0)),
                66 => Action::Grass(Tab(2)),
                70 => Action::Grass(Preset(5)),
                74 => Action::Grass(Preset(6)),
                75 => Action::Grass(Camera(4)),
                76 => Action::Grass(Tab(6)),
                77 => Action::Grass(Prairie),
                78 => Action::Grass(Paint),
                79..=84 => Action::Grass(Stage(self.frames as usize - 79)),
                85 => Action::Grass(Isolate),
                86 => Action::Grass(Automatic),
                87 => Action::Grass(Paint),
                88 => Action::Grass(Prairie),
                89 => Action::Grass(Preset(5)),
                90 => Action::Grass(Prairie),
                91 => Action::Grass(Preset(2)),
                92 => Action::Grass(Prairie),
                93 | 99 => Action::Grass(Gpu),
                94 => Action::Grass(Paint),
                95 => Action::Grass(Stage(2)),
                96 => Action::Grass(Isolate),
                97 => Action::Grass(Automatic),
                98 => Action::Grass(Prairie),
                100 => Action::Grass(Tab(7)),
                101 => Action::Grass(Rain),
                102 => Action::Grass(Try(false)),
                103 | 105 => {
                    self.editor.meadow.click = Some([0.55, 0.62]);
                    self.editor.meadow.action += 1;
                    return Ok(());
                }
                104 => Action::Grass(Try(true)),
                106 => Action::Grass(Clear),
                107 => Action::Grass(Prairie),
                108 => Action::Grass(WalkMode),
                109 => Action::Grass(Pace),
                110..=115 => {
                    self.editor.meadow.walk.advance(0., 0.08, 0.);
                    return Ok(());
                }
                116 => Action::Grass(Clear),
                117 => Action::Grass(Prairie),
                _ => return Ok(()),
            }
        } else {
            match self.frames {
                0 if self.editor.comparing => Action::Compare,
                0 => Action::Pin,
                1 => Action::Lod(3),
                3 => Action::Lod(4),
                4 => Action::Lod(5),
                6 => Action::Lod(0),
                2 => Action::Species(Preset::Keyaki),
                5 => Action::Tab(fields::Tab::Curves),
                8 => Action::Mode(Mode::Exposure),
                11 => Action::Compare,
                14 => Action::Mode(Mode::Skeleton),
                17 => Action::Compare,
                20 => Action::Tab(fields::Tab::Site),
                23 => Action::Mode(Mode::Bare),
                26 => Action::Lod(2),
                29 => Action::Species(Preset::Akamatsu),
                32 => Action::Mode(Mode::Tree),
                35 => Action::Undo,
                38 => Action::Redo,
                40 => Action::Transfer(LeafNormals::Branch),
                41 => Action::Lod(1),
                43 => Action::Transfer(LeafNormals::Hybrid),
                44 => Action::Lod(0),
                46 => Action::Mode(Mode::Normals),
                47 => Action::Reset,
                48 => Action::Light(Lighting::Back),
                49 => Action::Mode(Mode::Tree),
                50 => Action::Light(Lighting::Day),
                52 => Action::Herb(HerbKind::Grass),
                54 => Action::Patch(true),
                56 => Action::Wind,
                58 => Action::Mode(Mode::Wire),
                60 => Action::Herb(HerbKind::Fern),
                62 => Action::Mode(Mode::Proxy),
                64 => Action::Lod(1),
                66 => Action::Mode(Mode::Normals),
                68 => Action::Herb(HerbKind::Sasa),
                70 => Action::Mode(Mode::Skeleton),
                72 => Action::Herb(HerbKind::YellowFlower),
                74 => Action::Herb(HerbKind::BlueFlower),
                76 => Action::Lod(2),
                78 => Action::Undo,
                80 => Action::Redo,
                82 => Action::Compare,
                84 => Action::Compare,
                86 => Action::Species(Preset::Sugi),
                _ => return Ok(()),
            }
        };
        let e = &mut self.editor;
        e.activate(action, sashiko_ui::Rect::UNIT, MouseButton::Left)
            .map_err(|e| e.to_string())?;
        let start = Instant::now();
        while e.studio.busy {
            e.poll().map_err(|e| e.to_string())?;
            if start.elapsed() > Duration::from_secs(20) {
                return Err("worker timeout".into());
            }
            std::thread::yield_now();
        }
        Ok(())
    }
}

impl WindowGame<Input> for Session {
    type Error = Box<dyn std::error::Error>;
    fn resize(&mut self, size: [u32; 2], _: bool) -> Result<()> {
        // Windows can repeat a size notification long after startup. Keep
        // pending edits and DPI changes, but don't rebuild an unchanged UI.
        self.editor.dirty |= self.size != size || self.panel.size != input::logical(&self.window);
        self.size = size;
        self.renderer.resize(size, self.scene.assets())?;
        Ok(())
    }
    fn update(&mut self, input: &mut Input, dt: Duration) -> Result<()> {
        #[cfg(feature = "capture")]
        if let Some(shot) = self.study.get((self.frames / self.photo.samples) as usize) {
            if self.frames.is_multiple_of(self.photo.samples) {
                shot.apply(&mut self.editor);
            }
            self.shot = Some((shot.path.clone(), self.frames));
        }
        #[cfg(feature = "capture")]
        if let Some((folder, count, yaw, zoom)) = &self.sequence {
            let f = self.frames as f32 / (*count - 1) as f32;
            let smooth = f * f * (3. - 2. * f);
            if self.editor.in_field() {
                self.editor.meadow.walk.route(f);
            }
            self.editor.orbit.yaw = yaw + 0.68 * (smooth - 0.5);
            self.editor.orbit.zoom = *zoom;
            self.editor.meadow.values[5] = self.frames as f32 / 30.;
            self.shot = Some((folder.join(format!("{:04}.png", self.frames)), self.frames));
        }
        if self.exercise {
            self.exercise()?;
        } else if !self.benchmark && !self.recording() {
            input.apply(&self.window, &mut self.panel, &mut self.editor)?;
            input.walk(&mut self.editor, dt.as_secs_f32());
        }
        if self.benchmark && self.editor.in_field() {
            let v = &mut self.editor.meadow;
            let f = self.frames.saturating_sub(60) as f32 / 240.;
            v.walk.route(f);
            if v.fast {
                v.walk.z = 100. - 200. * f;
                v.walk.x = 36. * (f * 8.).sin();
            }
        }
        let start = Instant::now();
        let recording = self.recording();
        let e = &mut self.editor;
        if let Err(err) = e.poll() {
            e.report(err);
        }
        self.scene.set_lighting(e)?;
        let logical = input::logical(&self.window);
        let camera = scene::camera(e, self.size, logical)?;
        #[cfg(feature = "capture")]
        let camera = self.photo.camera(camera, e, self.frames)?;
        self.renderer.set_camera(camera.camera);
        if e.dirty {
            self.panel.prepare(e, logical)?;
            self.scene.prepare(&mut self.renderer, &self.panel, e)?;
            e.dirty = false;
        }
        let sequence_time =
            recording && matches!(e.shown().as_ref(), crate::studio::Preview::Pine(_));
        if e.wind && !sequence_time {
            self.elapsed += dt;
            e.meadow.elapsed += dt.as_secs_f32();
        }
        let seconds = if sequence_time {
            e.meadow.values[5]
        } else {
            self.elapsed.as_secs_f32()
        };
        self.scene.pose(e, camera, seconds)?;
        if self.benchmark && self.frames >= 60 {
            self.perf.update = start.elapsed();
            self.perf.triangles = self.scene.draw_counts();
        }
        Ok(())
    }
    fn draw(&mut self) -> Result<Presentation> {
        let draw =
            |frame: &mut sashiko_renderer_pbr::Frame<'_>| self.scene.draw(frame, &self.panel);
        #[cfg(feature = "capture")]
        let result = if self
            .shot
            .as_ref()
            .is_some_and(|(_, n)| *n == self.frames || self.photo.samples > 1)
        {
            if !self.renderer.capture_available() {
                return Err("display capture unavailable".into());
            }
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
                if let Some((path, n)) = &self.shot
                    && (*n == self.frames || self.photo.samples > 1)
                {
                    capture(&mut self.renderer, path, self.frames, &mut self.photo)?;
                }
                Presentation::Presented(Instant::now())
            }
            PresentOutcome::RecreateRequired => Presentation::Resize,
            _ => Presentation::Retry,
        })
    }
    fn presented(&mut self, interval: Duration) {
        if self.benchmark && self.frames >= 60 {
            self.timings.push(interval.as_secs_f32() * 1000.);
            self.perf.sample(&mut self.renderer);
        }
        self.frames += 1;
    }
}

#[cfg(feature = "capture")]
fn capture(
    renderer: &mut WindowRenderer,
    path: &Path,
    tag: u64,
    photo: &mut pine::photo::Exposure,
) -> Result<()> {
    if !renderer.wait_idle(Duration::from_secs(15))? {
        return Err("capture timeout".into());
    }
    let c = renderer.take_capture()?.ok_or("missing capture")?;
    if c.tag != tag {
        return Err("stale capture".into());
    }
    if photo.samples > 1 {
        return photo.record(path, c.extent, c.bytes, tag);
    }
    let srgb: [u8; 256] = std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        let s = if x <= 0.0031308 {
            12.92 * x
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        (s * 255.).round() as u8
    });
    let rgba = c
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, _]| [srgb[r as usize], srgb[g as usize], srgb[b as usize], 255])
        .collect::<Vec<_>>();
    crate::texture::save_png(
        path,
        c.extent[0] as usize,
        c.extent[1] as usize,
        rgba.as_flattened(),
    )
    .map_err(|e| e.to_string().into())
}

fn frame_plant(e: &mut Editor, frame: &str) {
    let p = e.shown().clone();
    if let crate::studio::Preview::Pine(tree) = p.as_ref() {
        e.orbit.frame(pine::Framing::parse(frame), &tree.model);
        return;
    }
    e.orbit.fit(&p);
    if p.lobes().is_some() && matches!(frame, "flank" | "rear") {
        e.orbit.yaw += if frame == "flank" { 1.39 } else { 3.07 };
        return;
    }
    if let crate::studio::Preview::Tree(t) = p.as_ref()
        && t.maps.woodland
        && matches!(frame, "bark" | "roots")
    {
        let roots = frame == "roots";
        let h = t.asset.height;
        let r = t.asset.collider.radius;
        let y = if roots {
            0.64 * r
        } else {
            1.2_f32.min(h * 0.126)
        };
        let span = if roots { 6.7 * r } else { 3.3 * r };
        e.orbit.pitch = if roots { 0.30 } else { 0.018 };
        let (look, right, up) = e.orbit.axes();
        let meters = e.orbit.meters;
        let target = Vec3::Y * y;
        let delta = target / meters - Vec3::Y * 0.5;
        e.orbit.zoom = (2.65 / (span * 2. / meters - delta.dot(look)).max(0.025)).clamp(1., 90.);
        e.orbit.pan = [delta.dot(right), 0.5 + delta.dot(up)];
        return;
    }
    if frame == "tip" {
        if let Some((leaves, shoot_span)) = p.woodland_foliage() {
            let (look, right, up) = e.orbit.axes();
            let h = p.height();
            // Pick a shoot on the near rim. Include its depth when fitting the
            // camera to avoid zooming past a needle on a slender cedar.
            let score = |v: Vec3| v.dot(right) - v.dot(look) * 0.64;
            if let Some(tip) = leaves
                .vertices
                .iter()
                .map(|v| v.position)
                .filter(|v| v.y() > 0.34 * h && v.y() < 0.78 * h)
                .max_by(|a, b| score(*a).total_cmp(&score(*b)))
            {
                let meters = e.orbit.meters;
                let target = tip - right * (shoot_span * 0.36);
                let delta = target / meters - Vec3::Y * 0.5;
                let span = shoot_span * 1.19 / meters;
                e.orbit.zoom = (2.65 / (span * 2. - delta.dot(look)).max(0.04)).clamp(1.2, 48.);
                e.orbit.pan = [delta.dot(right), 0.5 + delta.dot(up)];
                return;
            }
        }
        let (_, right, up) = e.orbit.axes();
        let (tip, span) = match p.as_ref() {
            crate::studio::Preview::Pine(_) => unreachable!(),
            crate::studio::Preview::Grass(g) => {
                (g.skeleton.axes[1].point(0.65), g.mesh.height * 0.18)
            }
            crate::studio::Preview::Imported(_) => (Vec3::Y * p.height(), p.height() * 0.25),
            crate::studio::Preview::Tree(p) => {
                // Follow the outermost live shoot, independent of card placement and LOD.
                let h = p.asset.height;
                let tip = p
                    .tree
                    .segments()
                    .iter()
                    .filter(|s| s.bud != Bud::Dead && s.tip.y() > h * 0.25)
                    .map(|s| s.tip)
                    .max_by(|a, b| a.dot(right).total_cmp(&b.dot(right)))
                    .unwrap_or(Vec3::Y * h);
                (tip, p.shoot_span() * 2.65)
            }
            crate::studio::Preview::Herb(h) => {
                let tip = h
                    .plant
                    .axes()
                    .map(|a| a[2])
                    .max_by(|a, b| a.y().total_cmp(&b.y()))
                    .unwrap_or_default();
                let scale = if h.asset.kind().is_flower() {
                    0.58
                } else {
                    0.92
                };
                (tip, h.asset.height * scale)
            }
        };
        let meters = e.orbit.meters;
        e.orbit.zoom = (meters / span).clamp(1.2, 6.5);
        e.orbit.pan = [
            tip.dot(right) / meters,
            0.5 + (tip / meters - Vec3::Y * 0.5).dot(up),
        ];
    } else if frame != "whole" {
        e.orbit.zoom = if frame == "detail" { 3.75 } else { 1.56 };
        e.orbit.pan[1] = p.height() * 0.69 / e.orbit.meters;
    }
}

#[cfg(feature = "capture")]
struct Shot {
    path: PathBuf,
    light: Lighting,
    frame: &'static str,
    mode: Mode,
    lod: usize,
}

#[cfg(feature = "capture")]
impl Shot {
    fn pine(out: &Path) -> Vec<Self> {
        let mut shots = Vec::new();
        for (light, name) in [
            (Lighting::Day, "day"),
            (Lighting::Side, "side"),
            (Lighting::Back, "back"),
        ] {
            for frame in pine::Framing::NAMES {
                shots.push(Self {
                    path: out.join(format!("{name}-{frame}.png")),
                    light,
                    frame,
                    mode: Mode::Tree,
                    lod: 0,
                });
            }
        }
        shots.push(Self {
            path: out.join("day-bare.png"),
            light: Lighting::Day,
            frame: "whole",
            mode: Mode::Bare,
            lod: 0,
        });
        shots
    }

    fn series(out: &Path, tree: bool, woodland: bool, has_master: bool) -> Vec<Self> {
        let mut shots = Vec::new();
        for (light, name) in Lighting::ALL
            .into_iter()
            .zip(["day", "front", "side", "back"])
        {
            if has_master {
                for frame in ["whole", "detail", "tip", "bark", "roots"] {
                    shots.push(Self {
                        path: out.join(format!("{name}-master-{frame}.png")),
                        light,
                        frame,
                        mode: Mode::Tree,
                        lod: 7,
                    });
                }
            }
            if woodland && matches!(light, Lighting::Day) {
                for frame in ["flank", "rear"] {
                    for lod in (has_master.then_some(7)).into_iter().chain(0..6) {
                        let id = if lod == 7 {
                            "master".to_owned()
                        } else {
                            lod.to_string()
                        };
                        shots.push(Self {
                            path: out.join(format!("{frame}-{id}.png")),
                            light,
                            frame,
                            mode: Mode::Tree,
                            lod,
                        });
                    }
                }
            }
            for lod in 0..if woodland {
                7
            } else if tree {
                6
            } else {
                3
            } {
                shots.push(Self {
                    path: out.join(format!("{name}-{lod}.png")),
                    light,
                    frame: "whole",
                    mode: Mode::Tree,
                    lod,
                });
            }
            for frame in ["detail", "tip"] {
                shots.push(Self {
                    path: out.join(format!("{name}-{frame}.png")),
                    light,
                    frame,
                    mode: Mode::Tree,
                    lod: 0,
                });
            }
        }
        shots.push(Self {
            path: out.join("normals.png"),
            light: Lighting::Day,
            frame: "crown",
            mode: Mode::Normals,
            lod: 0,
        });
        shots
    }
    fn apply(&self, e: &mut Editor) {
        e.lighting = self.light;
        e.mode = self.mode;
        e.lod = self.lod;
        e.dirty = true;
        frame_plant(e, self.frame);
    }
}

fn open(
    d: Document,
    materials: PathBuf,
    out: &Path,
    args: &ArgMatches,
) -> Result<(WindowHost<Input>, Session, Option<usize>)> {
    let studio = Studio::new(d, materials.clone()).map_err(|e| e.to_string())?;
    let mut editor = Editor::new(studio, out.to_owned());
    if let Some(root) = args.get_one::<PathBuf>("library")
        && let Document::Grass(design) = editor.studio.document()
    {
        editor.meadow.library = Some(root.clone());
        editor.meadow.key = args.get_one::<String>("preset").cloned();
        editor.meadow.initial = Some(design.plot);
    }
    if let Some(path) = args.get_one::<PathBuf>("tree") {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("tree"))
        {
            return Err("--tree requires a .tree file".into());
        }
        editor.open(path.clone()).map_err(|e| e.to_string())?;
    }
    let woodland = editor.shown().lobes().is_some();
    editor.lod = match args.get_one::<String>("lod").unwrap().as_str() {
        "impostor" => 4,
        "master" => 7,
        "auto" if woodland => 6,
        "auto" => 5,
        n => n.parse()?,
    };
    let selected = args.get_one::<String>("lod").unwrap();
    if selected == "master" && (!woodland || editor.shown().tree().is_none()) {
        return Err("master selection requires a woodland specimen".into());
    }
    if selected == "impostor" && woodland {
        return Err("woodland has no impostors, use 5 for the coarsest crown".into());
    }
    let stand =
        matches!(editor.shown().as_ref(),crate::studio::Preview::Grass(g) if g.levels.is_some());
    if !stand
        && (args.get_flag("prairie")
            || args.get_flag("gpu-grass")
            || args.get_flag("lod-colors")
            || matches!(selected.as_str(), "4" | "5") && !woodland)
    {
        return Err("grass LOD options require a stand".into());
    }
    if stand && selected == "impostor" {
        return Err("use --lod 0 through 5 or auto for grass stands".into());
    }
    if stand {
        editor.meadow.level = if selected == "auto" { 0 } else { editor.lod };
        editor.meadow.automatic = selected == "auto";
        editor.meadow.colors = args.get_flag("lod-colors");
        editor.meadow.gpu = args.get_flag("gpu-grass");
        editor.meadow.fast = args.get_flag("fast-route");
        editor.lod = 0;
    }
    editor.mode = match args.get_one::<String>("view").unwrap().as_str() {
        "normals" => Mode::Normals,
        "bare" => Mode::Bare,
        "wire" => Mode::Wire,
        "proxy" => Mode::Proxy,
        "skeleton" => Mode::Skeleton,
        "light" => Mode::Exposure,
        _ => Mode::Tree,
    };
    if editor.display_lod() != editor.lod {
        return Err("extended LODs require a tree in the whole model view".into());
    }
    if !editor.mode.available(editor.shown()) {
        return Err("selected view is unavailable for this plant".into());
    }
    editor.lighting = match args.get_one::<String>("lighting").unwrap().as_str() {
        "front" => Lighting::Front,
        "side" => Lighting::Side,
        "back" => Lighting::Back,
        _ => Lighting::Day,
    };
    let frame = args.get_one::<String>("framing").unwrap();
    if (pine::Framing::parse(frame).is_bark() || matches!(frame.as_str(), "roots" | "cone"))
        && !matches!(editor.shown().as_ref(), crate::studio::Preview::Pine(_))
        && !(matches!(frame.as_str(), "bark" | "roots")
            && editor.shown().tree().is_some_and(|t| t.maps.woodland))
    {
        return Err("this framing requires an akamatsu-master or a woodland stem".into());
    }
    frame_plant(&mut editor, frame);
    let exercise = args.get_flag("exercise");
    let benchmark = args.get_flag("benchmark");
    editor.wind = args.get_flag("breeze") || benchmark;
    editor.meadow.clean = args.get_flag("clean");
    editor.meadow.cloud = args.get_flag("cloud");
    editor.meadow.values[0] = if args.get_flag("wet") { 1. } else { 0. };
    if let Some(cam) = args.get_one::<String>("camera") {
        editor
            .grass(meadow::Command::Camera(match cam.as_str() {
                "macro" => 0,
                "near" => 4,
                "low" => 1,
                "eye" => 2,
                _ => 3,
            }))
            .map_err(|e| e.to_string())?;
    }
    if args.get_flag("prairie") {
        editor
            .grass(meadow::Command::Prairie)
            .map_err(|e| e.to_string())?;
        if let Some(cam) = args.get_one::<String>("camera") {
            editor.meadow.walk.height = match cam.as_str() {
                "low" => 0.4,
                "eye" => 1.6,
                "top" => 15.,
                _ => return Err("use low, eye or top on the prairie".into()),
            };
            if cam == "top" {
                editor.meadow.walk.pitch = 0.94
            }
        }
    }
    if stand {
        editor.meadow.automatic = selected == "auto"
            || (args.get_flag("prairie")
                && args.value_source("lod") != Some(clap::parser::ValueSource::CommandLine));
        if selected != "auto" {
            editor.meadow.level = selected.parse()?;
        }
    }
    let limit = if benchmark {
        Some(301)
    } else {
        exercise.then_some(if matches!(editor.studio.document(), Document::Grass(_)) {
            118
        } else {
            93
        })
    };
    #[cfg(feature = "capture")]
    let shot = args.get_one::<PathBuf>("shot").cloned();
    #[cfg(feature = "capture")]
    let study = if args.get_flag("study") {
        std::fs::create_dir_all(out)?;
        if matches!(editor.shown().as_ref(), crate::studio::Preview::Pine(_)) {
            Shot::pine(out)
        } else {
            Shot::series(
                out,
                editor.shown().canopy().is_some(),
                editor.shown().lobes().is_some(),
                editor.shown().tree().is_some_and(|t| t.maps.woodland),
            )
        }
    } else {
        Vec::new()
    };
    #[cfg(feature = "capture")]
    let sequence = args
        .get_one::<u32>("sequence")
        .map(|&n| (out.to_owned(), n, editor.orbit.yaw, editor.orbit.zoom));
    #[cfg(feature = "capture")]
    if sequence.is_some() {
        std::fs::create_dir_all(out)?;
        if !matches!(editor.shown().as_ref(), crate::studio::Preview::Pine(_)) {
            editor.wind = false;
        }
    }
    #[cfg(feature = "capture")]
    let samples = args.get_one::<u64>("photo-samples").copied().unwrap_or(1);
    #[cfg(feature = "capture")]
    if samples > 1
        && ((shot.is_none() && study.is_empty())
            || !matches!(editor.shown().as_ref(), crate::studio::Preview::Pine(_)))
    {
        return Err("--photo-samples requires an akamatsu-master still or study".into());
    }
    #[cfg(feature = "capture")]
    let limit = limit
        .or_else(|| sequence.as_ref().map(|s| s.1 as usize))
        .or_else(|| shot.is_some().then_some(samples as usize))
        .or_else(|| (!study.is_empty()).then_some(study.len() * samples as usize));
    let host = WindowHost::open(
        "Sashiko   /   植生スタジオ",
        if benchmark || editor.meadow.clean {
            [1920, 1080]
        } else {
            [1500, 920]
        },
        Input::default(),
        Duration::from_secs(15),
    )?;
    let window = host.window();
    window.set_min_inner_size(Some(LogicalSize::new(panel::MIN[0], panel::MIN[1])));
    let size = window.inner_size().into();
    let logical = input::logical(&window);
    let backend = if args.get_flag("vulkan") {
        RuntimeConfig::Vulkan(Default::default())
    } else {
        RuntimeConfig::D3D12(Default::default())
    };
    let resources = Resources::locate();
    let (mut scene, mut renderer) = scene::Scene::new(
        &resources,
        window.clone(),
        backend,
        scene::camera(&editor, size, logical)?,
        materials,
    )?;
    let mut panel = Panel::new(&resources.font)?;
    panel.prepare(&editor, logical)?;
    scene.prepare(&mut renderer, &panel, &editor)?;
    editor.dirty = false;
    #[cfg(feature = "capture")]
    if shot.is_some() || !study.is_empty() || sequence.is_some() {
        renderer.prepare_capture(scene.assets(), false)?;
    }
    if benchmark {
        if let crate::studio::Preview::Pine(p) = editor.shown().as_ref() {
            let unique = p
                .model
                .surfaces()
                .map(|(part, _)| part.mesh.indices.len() / 3)
                .sum::<usize>();
            println!(
                "pine master: {unique} unique triangles, {} placed (study ground excluded)",
                p.model.triangles()
            );
        }
        renderer.set_graph_profiling(true)?;
    }
    let session = Session {
        timings: Vec::with_capacity(241),
        perf: Metrics {
            samples: Vec::with_capacity(241),
            ..Default::default()
        },
        benchmark,
        #[cfg(feature = "capture")]
        sequence,
        window,
        size,
        renderer,
        scene,
        editor,
        panel,
        frames: 0,
        elapsed: Duration::ZERO,
        exercise,
        #[cfg(feature = "capture")]
        shot: shot.map(|p| (p, limit.unwrap() as u64 - 1)),
        #[cfg(feature = "capture")]
        study,
        #[cfg(feature = "capture")]
        photo: pine::photo::Exposure::new(samples),
    };
    Ok((host, session, limit))
}

impl Session {
    fn close(self) -> Result<()> {
        let mut runtime = self.renderer.into_runtime()?;
        self.scene.close(&mut runtime)?;
        validation(runtime)
    }
}

pub fn run(
    d: Document,
    materials: PathBuf,
    out: &Path,
    args: &ArgMatches,
    library: Option<&sashiko_asset_library::Library>,
) -> Result<()> {
    let project = library
        .map(|lib| {
            sashiko_asset_library::DesignEdit::from_library(
                lib,
                args.get_one::<String>("preset").unwrap(),
            )
        })
        .transpose()?;
    let (host, mut session, limit) = open(d, materials, out, args)?;
    session.editor.project = project;
    let result = host.run(
        &mut session,
        limit,
        Duration::from_secs(if limit.is_some_and(|n| n > 60) {
            600
        } else {
            60
        }),
    );
    let frames = session.frames;
    if !session.timings.is_empty() {
        let times = &mut session.timings;
        times.sort_by(f32::total_cmp);
        println!(
            "{:?} {} frames, {:.2} fps, p50 {:.2} ms p95 {:.2} ms",
            session.size,
            times.len(),
            1000. * times.len() as f32 / times.iter().sum::<f32>(),
            times[times.len() / 2],
            times[times.len() * 95 / 100]
        );
    }
    let profile = if session.benchmark && result.is_ok() {
        session.perf.report(&mut session.renderer)
    } else {
        Ok(())
    };
    let closed = session.close();
    result?;
    closed?;
    profile?;
    println!("{frames} frames presented");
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

#[cfg(all(test, feature = "memory-profiling"))]
mod tests {
    use super::*;
    use sashiko_renderer_pbr::core::measurement::{CountingAllocator, NativeEvent, Snapshot};
    use std::alloc::System;

    #[global_allocator]
    static HEAP: CountingAllocator<System> = CountingAllocator::new(System);

    #[test]
    #[ignore = "requires a real GPU, the source assets and a dedicated test process"]
    fn steady_preview() -> Result<()> {
        let preset = std::env::var("SASHIKO_VEGETATION_PRESET").unwrap_or_else(|_| "keyaki".into());
        let mut args = vec!["vegetation", "edit", "--out", ".", "--preset", &preset];
        let field = std::env::var_os("SASHIKO_VEGETATION_PRAIRIE").is_some();
        if field {
            args.extend(["--prairie", "--clean"]);
        }
        if std::env::var_os("SASHIKO_VEGETATION_GPU_GRASS").is_some() {
            args.push("--gpu-grass");
        }
        match std::env::var("SASHIKO_VEGETATION_API")?.as_str() {
            "vulkan" => args.push("--vulkan"),
            "d3d12" => {}
            _ => return Err("expected d3d12 or vulkan".into()),
        }
        let parsed = crate::command().try_get_matches_from(args)?;
        let (mut host, mut session, _) = open(
            Document::from_args(parsed.subcommand_matches("edit").unwrap())
                .map_err(|e| e.to_string())?,
            crate::source_dir().join("materials"),
            Path::new("."),
            parsed.subcommand_matches("edit").unwrap(),
        )?;
        // Pump native events separately. Use fixed inputs so moving the OS
        // pointer can't change a control or rebuild the UI during the sample.
        let mut input = Input::default();
        let dt = Duration::from_secs_f32(1. / 60.);
        let herb = session.editor.shown().canopy().is_none();
        session.editor.wind = true;
        let grass = matches!(
            session.editor.shown().as_ref(),
            crate::studio::Preview::Grass(_)
        );
        let modes = if matches!(
            session.editor.shown().as_ref(),
            crate::studio::Preview::Pine(_)
        ) {
            ["idle", "orbit", "branches"]
        } else if field {
            ["idle", "cross", "fixed"]
        } else {
            ["idle", "orbit", if grass { "soil" } else { "lod" }]
        };
        let mut totals = [Snapshot::default(); 3];
        for (mode, total) in modes.into_iter().zip(&mut totals) {
            for frame in 0..72 {
                host.pump(Duration::ZERO);
                if host.closed() {
                    return Err("preview closed early".into());
                }
                if let Some(size) = host.take_resize() {
                    session.resize(size, false)?;
                }
                if mode == "idle" && frame == 12 {
                    // A late, redundant notification must leave this update
                    // inside the prepared steady-state allocation budget.
                    session.resize(session.size, false)?;
                }
                let before = Snapshot::now();
                if mode == "orbit" {
                    session.editor.orbit.yaw += 0.025;
                }
                if mode == "cross" {
                    session.editor.meadow.walk.route(frame as f32 / 71.);
                }
                if mode == "fixed" {
                    session.editor.meadow.automatic = false;
                    session.editor.meadow.level = frame % 6;
                }
                if mode == "soil" {
                    session.editor.meadow.soil = frame % 2 == 0;
                }
                if mode == "branches" {
                    session.editor.mode = if frame % 2 == 0 {
                        Mode::Tree
                    } else {
                        Mode::Bare
                    };
                    session.editor.site_visible = frame % 3 != 0;
                }
                session.update(&mut input, dt)?;
                if mode == "lod" {
                    // Exercise the prepared selection separately from HUD
                    // re-layout, glyph upload and preview regeneration.
                    session.editor.lod = frame % if herb { 3 } else { 6 };
                    session.editor.mode = if session.editor.shown().tree().is_none()
                        || session.editor.lod > 2
                        || frame % 2 == 0
                    {
                        Mode::Tree
                    } else {
                        Mode::Bare
                    };
                    session.scene.prepare(
                        &mut session.renderer,
                        &session.panel,
                        &session.editor,
                    )?;
                    let camera = scene::camera(
                        &session.editor,
                        session.size,
                        input::logical(&session.window),
                    )?;
                    session.scene.pose(&session.editor, camera, 0.)?;
                }
                let start = Instant::now();
                loop {
                    match session.draw()? {
                        Presentation::Presented(_) => break,
                        Presentation::Resize => return Err("unexpected resize".into()),
                        Presentation::Retry => std::thread::yield_now(),
                    }
                    if start.elapsed() > Duration::from_secs(30) {
                        return Err("preview timed out".into());
                    }
                }
                session.presented(dt);
                if frame >= 8 {
                    total.accumulate(Snapshot::now().since(before));
                }
            }
        }
        session.close()?;
        for (mode, mut total) in modes.into_iter().zip(totals) {
            eprintln!("{mode} (64 frames): {total:?}");
            // Resetting an existing pool is allowed. All other counters,
            // including deallocations and overflow, must remain clear.
            total.native[NativeEvent::Reset as usize] = 0;
            assert_eq!(total, Snapshot::default(), "{mode}");
        }
        Ok(())
    }
}
