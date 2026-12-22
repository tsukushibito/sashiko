use super::editor::{Editor, Lighting, Mode};
use crate::{Document, Result, studio::Preview};
use sashiko_asset_library::{DesignEdit, Library};
use sashiko_vegetation_cook::grass::{GrassDesign, PRESETS, Plot, Season};
use std::path::PathBuf;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Stage(usize),
    Automatic,
    ResetLod(Option<sashiko_vegetation_cook::grass::lod::Knob>),
    Paint,
    Gpu,
    Isolate,
    Prairie,
    Preset(usize),
    Tab(usize),
    Species(usize),
    Camera(usize),
    Diagnostic(u32),
    Ground,
    Cloud,
    Wind(usize),
    Update(usize),
    Promote,
    Blossom,
    SetSeason(Season),
    Climate(usize),
    Response(usize),
    Rain,
    WalkMode,
    Try(bool),
    Clear,
    Pace,
}
pub const CLIMATE: [(&str, f32, f32); 8] = [
    ("濡れ", 0., 1.),
    ("風速  m/s", 0., 16.),
    ("風向  °", -180., 180.),
    ("乱流  m/s", 0., 4.),
    ("突風  m/s", 0., 12.),
    ("時刻  s", 0., 30.),
    ("太陽方位  °", -180., 180.),
    ("太陽高度  °", 4., 88.),
];
pub struct View {
    pub level: usize,
    pub automatic: bool,
    pub colors: bool,
    pub gpu: bool,
    pub fast: bool,
    pub prairie: bool,
    pub isolate: bool,
    pub walk: super::prairie::Walk,
    pub tab: usize,
    pub species: usize,
    pub channel: u32,
    pub soil: bool,
    pub cloud: bool,
    pub values: [f32; 8],
    pub library: Option<PathBuf>,
    pub key: Option<String>,
    pub initial: Option<Plot>,
    pub clean: bool,
    pub elapsed: f32,
    pub rain: usize,
    pub walking: bool,
    pub running: bool,
    pub test: Option<bool>,
    pub action: u64,
    pub click: Option<[f32; 2]>,
    pub reset: u64,
}
impl View {
    pub fn new(p: &Preview) -> Self {
        let mut v = Self {
            level: 0,
            automatic: false,
            colors: false,
            gpu: false,
            fast: false,
            prairie: false,
            isolate: false,
            walk: Default::default(),
            tab: 0,
            species: 0,
            channel: 0,
            soil: false,
            cloud: false,
            values: [0., 2., 75., 0.42, 2., 0., -42., 42.],
            library: None,
            key: None,
            initial: None,
            clean: false,
            elapsed: 0.,
            rain: 0,
            walking: false,
            running: false,
            test: None,
            action: 0,
            click: None,
            reset: 0,
        };
        if let Preview::Grass(g) = p {
            v.reset(&g.design)
        }
        v
    }
    pub(super) fn save_grass(
        &self,
        edit: &mut DesignEdit,
        g: &GrassDesign,
    ) -> Result<&'static str> {
        // Paired standard stands are two snapshots of one crown layout.
        // Previewing autumn from summer must not make both IDs flower.
        let (season, other, sibling) = match self.key.as_deref() {
            Some("susuki-summer") => (Season::Summer, Season::Autumn, "susuki-autumn"),
            Some("susuki-autumn") => (Season::Autumn, Season::Summer, "susuki-summer"),
            _ => {
                edit.save(serde_json::to_value(g)?)?;
                return Ok("プロジェクトの草地を保存しました");
            }
        };
        let root = self.library.as_ref().ok_or("missing grass library")?;
        let lib = Library::open(root)?;
        let mut own = g.clone();
        own.set_season(season)?;
        if let Some(peer) = lib.materials.get(sibling) {
            let key = self.key.as_deref().ok_or("missing stand key")?;
            let decode = |record: &sashiko_asset_library::Record| -> Result<GrassDesign> {
                Ok(serde_json::from_value(
                    record.design.clone().ok_or("missing grass design")?,
                )?)
            };
            let mut previous = decode(lib.get(key)?)?;
            previous.set_season(other)?;
            // A separately authored season must never be overwritten.
            if previous == decode(peer)? {
                let mut guard = DesignEdit::from_library(&lib, sibling)?;
                let mut alternate = g.clone();
                alternate.set_season(other)?;
                DesignEdit::save_batch([
                    (edit, serde_json::to_value(&own)?),
                    (&mut guard, serde_json::to_value(alternate)?),
                ])?;
                return Ok("夏と秋のススキ群落を保存しました");
            }
        }
        edit.save(serde_json::to_value(own)?)?;
        Ok(match season {
            Season::Summer => "夏のススキ群落のみ保存しました",
            Season::Autumn => "秋のススキ群落のみ保存しました",
        })
    }

    fn reset(&mut self, g: &GrassDesign) {
        self.species = g.single().unwrap_or(usize::from(g.season().is_some()));
        self.soil = g.single().is_none();
        self.prairie = false;
        self.isolate = false;
        self.automatic = false;
        self.colors = false;
        self.gpu = false;
        self.level = 0;
        self.tab = if self.soil { 3 } else { 0 };
        self.channel = 0;
    }
}
impl Editor {
    pub(super) fn grass(&mut self, c: Command) -> Result<()> {
        use Command::*;
        match c {
            Tab(n) => {
                self.meadow.tab = n;
                if n == 7 && matches!(self.shown().as_ref(),Preview::Grass(g) if g.levels.is_some())
                {
                    self.meadow.gpu = true;
                    self.mode = Mode::Tree;
                }
            }
            Response(_) => unreachable!(),
            Rain => {
                self.meadow.rain = (self.meadow.rain + 1) % 4;
                self.wind = true;
            }
            WalkMode => {
                self.meadow.walking ^= true;
                self.wind = true;
            }
            Pace => self.meadow.running ^= true,
            Clear => {
                self.meadow.reset += 1;
                self.meadow.click = None;
                self.meadow.test = None;
                self.meadow.rain = 0;
            }
            Try(rain) => {
                self.meadow.test = if self.meadow.test == Some(rain) {
                    None
                } else {
                    Some(rain)
                };
                self.wind = true;
            }
            Stage(level) => {
                self.mode = Mode::Tree;
                self.meadow.level = level;
                self.meadow.automatic = false;
            }
            Automatic => {
                self.mode = Mode::Tree;
                self.meadow.automatic = true;
                self.meadow.isolate = false;
            }
            Isolate => {
                if self.in_field() && !self.meadow.automatic {
                    self.meadow.isolate ^= true;
                }
            }
            Gpu => {
                self.mode = Mode::Tree;
                self.meadow.gpu ^= true;
            }
            Paint => self.meadow.colors ^= true,
            Prairie => {
                self.mode = Mode::Tree;
                self.meadow.prairie ^= true;
                self.meadow.automatic = true;
                self.meadow.isolate = false;
                self.meadow.tab = 6;
                self.meadow.soil = true;
            }
            ResetLod(knob) => {
                let mut doc = self.studio.document().clone();
                if let Document::Grass(g) = &mut doc {
                    let s = &mut g.lod[self.meadow.level];
                    if let Some(k) = knob {
                        *k.slot(s) = None
                    } else {
                        *s = Default::default()
                    }
                    self.change(doc, false, false)?;
                }
            }
            Species(i) => self.meadow.species = i,
            Ground => self.meadow.soil ^= true,
            Cloud => self.meadow.cloud ^= true,
            Diagnostic(i) => {
                self.mode = Mode::Tree;
                self.meadow.channel = i;
            }
            Wind(i) => {
                let (speed, noise, gust) =
                    [(0., 0., 0.), (2.4, 0.45, 1.6), (9., 1., 1.4), (4., 1.4, 7.)][i];
                let p = &mut self.meadow.values;
                p[1] = speed;
                p[3] = noise;
                p[4] = gust;
                self.wind = i != 0;
            }
            Climate(_) => unreachable!(),
            Camera(i) if self.in_field() && (1..=3).contains(&i) => {
                self.meadow.walk.height = [0., 0.4, 1.6, 15.][i];
                self.meadow.walk.pitch = if i == 3 { 0.94 } else { 0.15 };
            }
            Camera(i) => {
                self.meadow.prairie = false;
                self.meadow.automatic = false;
                self.meadow.level = 0;
                let shown = self.shown().clone();
                let o = &mut self.orbit;
                o.fit(&shown);
                if let Preview::Grass(g) = shown.as_ref() {
                    let h = g.mesh.height;
                    let (elevation, distance, target) = match i {
                        4 => {
                            let p = close_target(g);
                            o.yaw = 0.;
                            o.pan[0] = p.x() / o.meters;
                            // Camera lies 30 cm in front of the target, including on a deep plot.
                            (p.y(), p.z() + 0.30, p.y())
                        }
                        0 => {
                            let a = g
                                .skeleton
                                .axes
                                .iter()
                                .filter(|a| a.part == sashiko_vegetation_cook::grass::Part::Leaf)
                                .min_by(|a, b| a.root.length().total_cmp(&b.root.length()))
                                .unwrap();
                            let p = a.point(0.52);
                            o.yaw = (-a.side.z()).atan2(a.side.x());
                            let (forward, right, _) = o.axes();
                            o.pan[0] = right.dot(p) / o.meters;
                            let dist = (a.width * 12. - p.dot(forward)).max(a.width * 6.);
                            (p.y() + 0.07 * dist, dist, p.y())
                        }
                        1 if g.design.season().is_some() => {
                            (0.4, g.design.stand.side * 0.5 + 0.83, 0.67)
                        }
                        2 if g.design.season().is_some() => {
                            (1.6, g.design.stand.side * 0.5 + 1.92, 0.81)
                        }
                        1 => (
                            0.4,
                            if g.design.single().is_some() {
                                0.61
                            } else {
                                0.86
                            },
                            h * 0.31,
                        ),
                        2 => (1.6, 1.85, 0.07),
                        _ => (o.meters * 1.72, o.meters * 0.13, 0.),
                    };
                    o.pitch = (elevation - target).atan2(distance);
                    o.pan[1] = target / o.meters;
                    o.zoom = o.meters * 1.72 / (elevation - target).hypot(distance);
                }
            }
            Preset(n) => {
                let mut g = GrassDesign::preset(PRESETS[n]).unwrap();
                if let Some(root) = &self.meadow.library {
                    let key = PRESETS[n];
                    let (doc, edit) = DesignEdit::snapshot(root, key)?;
                    g = serde_json::from_value(doc)?;
                    g.validate()?;
                    self.meadow.key = Some(key.into());
                    self.meadow.initial = Some(g.plot);
                    self.project = Some(edit);
                }
                self.meadow.reset(&g);
                self.change(Document::Grass(Box::new(g)), false, true)?;
                if self.meadow.library.is_some() {
                    self.studio.reset_history();
                }
            }
            Promote => {
                if let Document::Grass(mut g) = self.studio.document().clone() {
                    if let Some(i) = g.single() {
                        g.plants[i].seed = g.seed;
                        if let (Some(edit), Some(id)) = (&self.project, &self.meadow.key) {
                            g.plants[i].revision = edit.version();
                            g.plants[i].id = id.clone();
                        }
                        g.stand.ratio = i as f32;
                        g.plot = Plot::Stand;
                    }
                    self.meadow.reset(&g);
                    if let Some(root) = &self.meadow.library {
                        let key = "custom-grass";
                        self.project = Some(DesignEdit::open(root, key)?);
                        self.meadow.initial = Some(Plot::Stand);
                        self.meadow.key = Some(key.into());
                    }
                    self.change(Document::Grass(g), false, true)?;
                    if self.meadow.library.is_some() {
                        self.status = "保存先は custom-grass です".into();
                        self.studio.reset_history();
                    }
                }
            }
            SetSeason(season) => {
                if let Document::Grass(mut g) = self.studio.document().clone() {
                    g.set_season(season)?;
                    self.change(Document::Grass(g), false, false)?;
                }
            }
            Blossom => {
                if let Document::Grass(mut g) = self.studio.document().clone() {
                    g.plants[1].bloom = if g.plants[1].bloom > 0. { 0. } else { 0.72 };
                    self.change(Document::Grass(g), false, false)?;
                }
            }
            Update(i) => {
                let Document::Grass(mut g) = self.studio.document().clone() else {
                    return Ok(());
                };
                let id = &g.plants[i].id;
                let (doc, revision) = if let Some(path) = &self.meadow.library {
                    let lib = Library::open(path)?;
                    let entry = lib.get(id)?;
                    (
                        serde_json::from_value(entry.design.clone().ok_or("missing grass")?)?,
                        entry.version,
                    )
                } else {
                    (
                        crate::read_file(
                            &self
                                .output
                                .parent()
                                .ok_or("missing directory")?
                                .join(id)
                                .join("design.json"),
                        )?,
                        g.plants[i]
                            .revision
                            .checked_add(1)
                            .ok_or("revision overflow")?,
                    )
                };
                let Document::Grass(latest) = doc else {
                    return Err("単株を選択してください".into());
                };
                if latest.single() != Some(i)
                    || latest.plants[i].susuki.is_some() != g.plants[i].susuki.is_some()
                {
                    return Err("草種が一致しません".into());
                }
                latest.validate()?;
                let mut plant = latest.plants[i].clone();
                // The saved stand chooses its season independently from
                // the reference plant being compared.
                plant.susuki = g.plants[i].susuki;
                plant.seed = latest.seed;
                plant.revision = revision;
                plant.id = id.to_owned();
                if g.plants[i] == plant {
                    self.status = "採用済みです".into();
                    return Ok(());
                }
                g.plants[i] = plant;
                self.studio.reference = self.studio.current()?.clone();
                self.change(Document::Grass(g), false, false)?;
                self.status =
                    "A は保存前、B は更新案。Space で比較、保存で採用、Ctrl+Z で戻す".into();
            }
        }
        Ok(())
    }
    pub fn change_climate(&mut self, i: usize, t: f32) {
        let (_, lo, hi) = CLIMATE[i];
        self.meadow.values[i] = lo + (hi - lo) * t.clamp(0., 1.);
        if i == 5 {
            self.wind = false;
            self.meadow.elapsed = 0.;
        }
        if i >= 6 {
            self.lighting = Lighting::Day
        }
        self.dirty = true;
    }
}

fn close_target(g: &crate::grass::Reference) -> sashiko_vegetation_cook::Vec3 {
    use sashiko_vegetation_cook::grass::Part;
    let facing = |a: &&sashiko_vegetation_cook::grass::Axis| a.root.z() - a.root.x().abs() * 1.5;
    let front = |part| {
        g.skeleton
            .axes
            .iter()
            .filter(|a| a.part == part)
            .max_by(|a, b| facing(a).total_cmp(&facing(b)))
    };
    if let Some(stalk) = front(Part::Culm) {
        stalk.point(1.) + sashiko_vegetation_cook::Vec3::Y * g.design.plants[1].plume * 0.38
    } else {
        front(Part::Leaf).unwrap().point(0.52)
    }
}
