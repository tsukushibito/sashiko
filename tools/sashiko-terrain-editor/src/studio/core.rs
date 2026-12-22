use super::*;
use controls::Input;
use lab::Brush;
pub(super) use panel::{LIMIT, Panel};
use sashiko::environment::{Keyframe, SECOND, Time, water::RainFlux};
use sashiko_world_cook::terrain::TerrainOperation;
use sashiko_world_review_core::terrain::{Candidate, PreparedEdit, Regeneration, TerrainReview};
use std::time::Instant;

const SIZE: [f32; 2] = [1440., 810.];
// The water checkpoint stores these indices. Keep their display order separate.
const HOURS: [(u64, &str); 5] = [
    (6 * 60 + 30, "6:30"),
    (9 * 60 + 45, "9:45"),
    (16 * 60 + 30, "16:30"),
    (22 * 60, "22:00"),
    (15 * 60 + 10, "15:10"),
];
const NIGHT_HOUR: usize = 3;
const BACKLIGHT_HOUR: usize = 4;
const HOUR_ORDER: [usize; HOURS.len()] = [0, 1, BACKLIGHT_HOUR, 2, NIGHT_HOUR];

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
        // The motor keeps a skin above its support. Inspection height is
        // measured from the actual floor, including an elevated slab.
        let eye = if self == Self::Close {
            s.rt.ground.ray(p + Vec3::Y * 0.12, -Vec3::Y * 0.37).unwrap_or(p) + Vec3::Y * 0.4
        } else {
            p + Vec3::Y * 1.55
        };
        s.rt.lens.eye = s.rt.ground.camera_position(
            p + Vec3::Y * 0.3, eye, 0.09);
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Outcrops,
    Stone(rocks::Command),
    Mode(Mode),
    Tool(Brush),
    Style(usize),
    Strength(i8),
    Feather(i8),
    Camera(usize),
    Layer(i32),
    Add,
    Layers,
    Pick(u64),
    Order(i32),
    Duplicate,
    Delete,
    Rename,
    Opacity(i8),
    Mask,
    Node(i32),
    NodeMove,
    NodeWidth,
    NodeHeight(i8),
    NodeDepth,
    Protect,
    Geology,
    Inspect,
    Library,
    Plants,
    SwitchSeason,
    PlantTool(u8),
    PlantSetting(usize, i8),
    PlantAdjust(i8),
    Map,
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

struct Comparison {
    origin: TerrainCook,
    water: sashiko::environment::water::TerrainWater,
    soil: Vec<[u8; 4]>,
}
struct Editor {
    rocks: rocks::Palette,
    planting: Option<u8>,
    grass_density: u8,
    grass_cogon: u8,
    grass_slot: usize,
    grass_here: sashiko::terrain::GrassOverride,
    selected: Option<u64>,
    plant: sashiko_world_cook::terrain::planting::PlantBrush,
    survey: usize,
    layers: bool,
    node: usize,
    protect: bool,
    geology: bool,
    regeneration: Option<Regeneration>,
    published: Option<(sashiko::asset::Digest, Option<u64>)>,
    review: TerrainReview,
    candidate: Option<Candidate>,
    comparison: Option<Comparison>,
    draft: Vec<[f32; 2]>,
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
    library_stamp: Option<std::time::SystemTime>,
}

pub(super) fn extent(width: u32) -> Result<[u32; 2]> {
    if !(640..=3840).contains(&width) || !width.is_multiple_of(16) {
        return Err("use a multiple of 16 between 640 and 3840 for --width".into());
    }
    Ok([width, width * 9 / 16])
}

pub(super) fn restore_palette(assets: &Path, cook: &TerrainCook) -> Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let script = std::env::var_os("SASHIKO_TERRAIN_LIBRARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| assets.parent().unwrap_or(assets).join("terrain_library.py"));
    let path = assets.join("palette.json");
    if !script.is_file() || !path.is_file() {
        return Ok(());
    }
    let previous: sashiko::terrain::GroundPalette = serde_json::from_slice(&std::fs::read(path)?)?;
    let base = assets.join("substrate.json");
    let substrate = cook
        .document()
        .substrate
        .clone()
        .unwrap_or_else(|| ["soil".into(), "gravel".into(), "stone".into()]);
    let changed = base.is_file()
        && serde_json::from_slice::<[String; 3]>(&std::fs::read(base)?)? != substrate;
    if changed || previous != cook.document().palette {
        let mut child = Command::new("python")
            .arg("-B")
            .arg(script)
            .arg(assets)
            .arg("--restore")
            .stdin(Stdio::piped())
            .spawn()?;
        let result = child
            .stdin
            .take()
            .ok_or("素材の入力を開けません")?
            .write_all(&serde_json::to_vec(&(substrate, &cook.document().palette))?);
        let status = child.wait()?;
        result?;
        if !status.success() {
            return Err("原本の素材を復元できません".into());
        }
    }
    Ok(())
}

impl Stage {
    fn install_edit(
        &mut self,
        renderer: &mut WindowRenderer,
        edit: PreparedEdit<'_>,
    ) -> Result<()> {
        self.replace_with(renderer, edit.cook().clone(), None, || {
            edit.commit()?;
            Ok(())
        })
    }
}

impl Editor {
    fn new(review: TerrainReview, light: Light) -> Self {
        let layer = review.cook().document().layers.last().map_or(0, |l| l.id);
        let last_request = review.data().requests.keys().next_back().cloned();
        let [lo, hi] = review.surface().grid().bounds();
        let focus = [
            (lo[0] + hi[0]) * 0.5 - 6_f32.min((hi[0] - lo[0]) * 0.25),
            (lo[1] + hi[1]) * 0.5,
        ];
        Self {
            review,
            rocks: rocks::Palette::default(),
            layer,
            candidate: None,
            planting: None,
            grass_density: 55,
            grass_cogon: 50,
            grass_slot: 0,
            grass_here: Default::default(),
            selected: None,
            plant: Default::default(),
            survey: 0,
            layers: false,
            protect: false,
            geology: false,
            node: 0,
            regeneration: None,
            published: None,
            comparison: None,
            draft: Vec::new(),
            part: 0,
            last_request,
            after: false,
            focus,
            mode: Mode::Edit,
            review_tab: false,
            brush: Brush::Raise,
            style: 0,
            strength: 1.,
            feather: 0.5,
            mixture: [0; 5],
            radius: 2.4,
            power: 0.5,
            path: Vec::with_capacity(4096),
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
            library_stamp: None,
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
            if self.after && self.comparison.is_none() {
                let mut original = lab::water(s.active_cook(), &s.rt.ground)?;
                original.restore(s.rt.weather.water.checkpoint())?;
                self.comparison = Some(Comparison {
                    origin: s.active_cook().clone(),
                    water: original,
                    soil: s.rt.weather.soil.clone(),
                });
            }
            let showing = if self.after {
                self.candidate.as_ref().map(Candidate::cook)
            } else {
                None
            }
            .unwrap_or_else(|| self.review.cook());
            self.sync = false;
            if s.active_cook().document() != showing.document()
                && let Err(err) = s.replace_with(
                    renderer,
                    showing.clone(),
                    self.comparison.as_ref().map(|x| &x.water),
                    || Ok(()),
                )
            {
                // A proposal cannot be adopted until it was displayed.
                // Return to the committed bed after a failed preview.
                self.sync = self.after;
                self.after = false;
                self.candidate = None;
                self.report(Err(err), scripted)?;
            }
            if !self.sync
                && !self.after
                && s.active_cook().document() == self.review.cook().document()
                && let Some(Comparison {
                    origin,
                    water,
                    soil,
                }) = self.comparison.take()
                && origin.document() == s.active_cook().document()
            {
                s.rt.weather.water = water;
                s.rt.weather.soil = soil;
            }
            if self.mode.grounded() {
                // Keep the floor below an overhang when an unrelated brush
                // changes the bed. A raised floor can engulf the old origin.
                s.feet = match s.rt.ground.feet_below(s.feet + Vec3::Y * 1.5, 512.) {
                    Some(p) => p,
                    None => s.rt.ground.feet([s.feet.x(), s.feet.z()])?,
                };
                self.mode.follow(s);
            }
            self.refresh = true;
            let layers = &self.review.cook().document().layers;
            if !layers.iter().any(|l| l.id == self.layer) {
                self.layer = layers.last().map_or(0, |l| l.id);
            }
        }
        if self.light != s.rt.light {
            if self.light != Light::Ibl && s.rt.probes.is_none() {
                if WindowProbes::supported(renderer)? {
                    let rays = s.rt.cover.rays(&s.rt.ground);
                    if !renderer.wait_idle(WAIT)? {
                        return Err("waiting for DDGI geometry".into());
                    }
                    s.rt.trace(renderer, rays)?;
                } else {
                    self.light = Light::Ibl;
                    self.message = "この GPU では DDGI を利用できません".to_owned();
                }
            }
            s.rt.light = self.light;
            if let Some(p) = &mut s.rt.probes {
                p.cut();
            }
            self.refresh = true;
            self.cut = true;
        }
        if self.cut {
            renderer.cut_camera(s.rt.lens.view(s.rt.extent)?)?;
            self.cut = false;
        }
        let advance = (!self.paused || self.step)
            && self.comparison.is_none()
            && !(self.review_tab && self.candidate.is_some());
        if advance || self.refresh {
            let dt = u64::from(advance);
            let water = &mut s.rt.weather.water;
            s.rt.snapshot = s.env.snapshot(Time {
                solar: HOURS[self.hour].0 * 60 * SECOND,
                weather: water.time() + dt * u64::from(lab::STEP) * SECOND,
                wind: s.rt.snapshot.time.wind + dt * SECOND / 60,
            });
            if advance && self.rain == 3 {
                water.step(RainFlux {
                    rain_mm_h: 0.,
                    evaporation_mm_h: 1600.,
                })?;
            } else {
                water.advance(&s.rt.snapshot)?;
            }
            s.rt.simulate(renderer, advance)?;
        } else {
            // Keep the weather steady. A contact voice must never loop on pause.
            s.rt.weather.sound.rustle([0.; 4], 0.)?;
            // DDGI can still converge while comparing the same wet surface.
            renderer.set_camera(s.rt.lens.view(s.rt.extent)?);
            s.rt.tick += 1;
        }
        self.refresh = false;
        self.step = false;
        if self.brush == Brush::Grass
            && let Some(pos) = self.aim
        {
            let values = s.rt.maps.composition(pos);
            self.dirty |= self.mixture != values;
            self.mixture = values;
        }
        if self.planting.is_some_and(|t| t >= 5)
            && let (Some(pos), Some(layout)) = (self.aim, &s.rt.ground.scene.meadow)
        {
            let v = layout.at(pos);
            self.dirty |= self.grass_here != v;
            self.grass_here = v;
        }
        let panel = s.panel.as_mut().ok_or("no editor panel")?;
        panel.update(
            self,
            s.rt.lens,
            &s.rt.weather.sound,
            &s.rt.weather.water,
            &s.rt.ground,
            renderer,
        )?;
        self.dirty = false;
        Ok(())
    }
}

// Only the authoring tools know the IDs of the standard seasonal pair.
// Runtime and cooked games just see their selected primary stand.
const SUMMER: &str = "susuki-summer";
const AUTUMN: &str = "susuki-autumn";

fn other_season(scene: &sashiko::terrain::TerrainLayout) -> Option<&'static str> {
    match scene.meadow.as_ref()?.stands[0].as_str() {
        SUMMER => Some(AUTUMN),
        AUTUMN => Some(SUMMER),
        _ => None,
    }
}

pub(super) fn set_stand(scene: &mut sashiko::terrain::TerrainLayout, slot: usize, key: String) {
    let layout = scene.meadow.get_or_insert_with(|| sashiko::terrain::Meadow {
        stands: ["mixed-grass", "turf", "cogon"].map(str::to_owned),
        seed: 42,
        patch_size_m: None,
        strokes: Vec::new(),
    });
    if slot == 0 {
        if matches!(key.as_str(), SUMMER | AUTUMN) {
            layout.patch_size_m.get_or_insert(6.5);
        } else if matches!(layout.stands[0].as_str(), SUMMER | AUTUMN) {
            layout.patch_size_m = None;
        }
    }
    layout.stands[slot] = key;
}

fn stand_ids(scene: &sashiko::terrain::TerrainLayout) -> impl Iterator<Item = &str> {
    // Prepare both variants once. A season edit then replaces just
    // the grass resources without recooking or reloading the trees.
    scene.meadow.iter().flat_map(|m| m.stands.iter().map(String::as_str))
        .chain(other_season(scene))
}

fn season_hint(next: &str) -> String {
    if next == AUTUMN {
        "夏のススキ　穂なし　　Y で秋に切替"
    } else {
        "秋のススキ　穂あり　　Y で夏に切替"
    }.into()
}

pub(super) fn plant_ids(
    layout: &sashiko::terrain::TerrainLayout,
) -> std::collections::BTreeSet<&str> {
    layout
        .plants
        .iter()
        .map(|p| p.asset.as_str())
        .chain(stand_ids(layout))
        .collect()
}
pub(super) fn prepare_plants(
    assets: &Path,
    layout: &sashiko::terrain::TerrainLayout,
) -> Result<()> {
    let script = std::env::var_os("SASHIKO_TERRAIN_LIBRARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| assets.parent().unwrap_or(assets).join("terrain_library.py"));
    if layout.plants.is_empty() && layout.meadow.is_none() {
        return Ok(());
    }
    let status = std::process::Command::new("python")
        .arg("-B")
        .arg(script)
        .arg(assets)
        .arg("--plants")
        .args(plant_ids(layout))
        .status()?;
    if !status.success() {
        return Err("植生の再生成に失敗しました".into());
    }
    Ok(())
}
