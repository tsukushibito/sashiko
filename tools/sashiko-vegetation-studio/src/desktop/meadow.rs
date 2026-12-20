use super::editor::{Editor, Lighting, Mode};
use crate::{Document, Result, studio::Preview};
use sashiko_vegetation_cook::grass::{GrassDesign, PRESETS, Plot};
use std::path::PathBuf;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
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
    Climate(usize),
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
}
impl View {
    pub fn new(p: &Preview) -> Self {
        let mut v = Self {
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
        };
        if let Preview::Grass(g) = p {
            v.reset(&g.design)
        }
        v
    }
    fn reset(&mut self, g: &GrassDesign) {
        self.species = g.single().unwrap_or(0);
        self.soil = g.single().is_none();
        self.tab = if self.soil { 3 } else { 0 };
        self.channel = 0;
    }
}
impl Editor {
    pub(super) fn grass(&mut self, c: Command) -> Result<()> {
        use Command::*;
        match c {
            Tab(n) => self.meadow.tab = n,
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
            Camera(i) => {
                let shown = self.shown().clone();
                let o = &mut self.orbit;
                o.fit(&shown);
                if let Preview::Grass(g) = shown.as_ref() {
                    let h = g.mesh.height;
                    let (elevation, distance, target) = match i {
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
                    let (doc, edit) = sashiko_asset_library::DesignEdit::snapshot(root, key)?;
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
                        self.project = Some(sashiko_asset_library::DesignEdit::open(root, key)?);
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
                    let lib = sashiko_asset_library::Library::open(path)?;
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
                if latest.single() != Some(i) {
                    return Err("草種が一致しません".into());
                }
                latest.validate()?;
                let mut plant = latest.plants[i].clone();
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
