use super::fields::{Field, Tab};
use super::pine::Framing;
use crate::{
    Document, Result, read_file,
    studio::{Preview, Studio},
};
use sashiko_ui::Rect;
use sashiko_vegetation_cook::Recipe;
use sashiko_vegetation_cook::{
    Vec3,
    herb::HerbKind,
    tree::{Habitat, LeafNormals, Preset, Simulation, SugiStand},
};
use std::{path::PathBuf, sync::Arc};
use winit::{event::MouseButton, keyboard::KeyCode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Tree,
    Bare,
    Skeleton,
    Exposure,
    Normals,
    Wire,
    Proxy,
}

impl Mode {
    pub fn available(self, preview: &Preview) -> bool {
        if matches!(preview, Preview::Pine(_)) {
            return matches!(self, Self::Tree | Self::Bare);
        }
        match self {
            Self::Skeleton => !matches!(preview, Preview::Imported(_)),
            Self::Bare => matches!(preview, Preview::Tree(_)) || preview.lobes().is_some(),
            Self::Exposure => matches!(preview, Preview::Tree(_)),
            Self::Proxy => matches!(preview,Preview::Herb(h) if h.asset.shadow.is_some()),
            _ => true,
        }
    }
}

/// The growth sun in the document is independent of studio illumination.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lighting {
    #[default]
    Day,
    Front,
    Side,
    Back,
}

impl Lighting {
    pub const ALL: [Self; 4] = [Self::Day, Self::Front, Self::Side, Self::Back];

    pub fn direction(self, orbit: &Orbit) -> [f32; 3] {
        if self == Self::Day {
            return [-0.47, 0.83, 0.55];
        }
        let (sin, cos) = orbit.yaw.sin_cos();
        let horizontal = match self {
            Self::Front => Vec3::new(sin, 0., cos),
            Self::Back => Vec3::new(-sin, 0., -cos),
            Self::Side => Vec3::new(-cos, 0., sin),
            Self::Day => unreachable!(),
        };
        (horizontal + Vec3::Y * 0.38).normalize_or_zero().to_array()
    }

    pub fn next(self) -> Self {
        match self {
            Self::Day => Self::Front,
            Self::Front => Self::Side,
            Self::Side => Self::Back,
            Self::Back => Self::Day,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Master,
    Woodland(sashiko_vegetation_cook::tree::woodland::Species),
    MeadowPine,
    CookPine,
    Frame(Framing),
    SiteVisible,
    Cloud,
    Wet,
    Grass(super::meadow::Command),
    Species(Preset),
    Herb(HerbKind),
    Patch(bool),
    Wind,
    Stand(SugiStand),
    Site(Habitat),
    Transfer(LeafNormals),
    Tab(Tab),
    Mode(Mode),
    Light(Lighting),
    Lod(usize),
    Model(Simulation),
    Undo,
    Redo,
    Save,
    Load,
    Export,
    Pin,
    Compare,
    Reset,
    Next,
    Edit(Option<Field>),
    Slide(Field),
    Curve(Field),
    Canvas,
}
#[derive(Clone, Copy)]
pub enum Drag {
    Orbit(bool),
    Climate(usize, Rect),
    Response(usize, Rect, bool),
    Adjust(Field, Rect, bool, bool),
}
#[derive(Default)]
pub struct Orbit {
    pub framing: Framing,
    pub fixed_patch: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub meters: f32,
}
impl Orbit {
    pub fn fit(&mut self, preview: &Preview) {
        if let Preview::Pine(p) = preview {
            self.frame(Framing::Whole, &p.model);
            return;
        }
        self.framing = Framing::Whole;
        self.fixed_patch = false;
        // Use identical framing for an exported and an editable tree,
        // even though the archive does not contain the growth skeleton.
        let woodland = preview.canopy().filter(|_| preview.lobes().is_some());
        self.meters = match preview {
            Preview::Pine(_) => unreachable!(),
            Preview::Grass(g) => g.mesh.height.max(g.mesh.span) * 1.16,
            // Fit the padded crown into a 4:3 area inside the viewport.
            // A square fit leaves wide oaks much smaller than conifers.
            _ if let Some(c) = woodland => (0.75 * c.size[0]).max(c.size[1]) * 0.90,
            Preview::Tree(t) => {
                let size = t.tree.segments().iter().fold(t.asset.height, |a, s| {
                    a.max(s.tip.x().hypot(s.tip.z()) * 1.8)
                });
                size + t.shoot_span() * 0.7
            }
            Preview::Imported(t) => t.model.canopy.size[0].max(t.model.canopy.size[1]),
            Preview::Herb(h) => h.asset.lods[0]
                .vertices
                .iter()
                .fold(h.asset.height * 1.15, |a, v| {
                    a.max(v.position.x().hypot(v.position.z()) * 1.86)
                }),
        }
        .max(0.1);
        self.zoom = 1.;
        self.pitch = match preview {
            Preview::Pine(_) | Preview::Tree(_) | Preview::Imported(_) => 0.10,
            Preview::Herb(h) if h.asset.kind().is_flower() => 0.65,
            Preview::Herb(h) if h.asset.kind() == HerbKind::Fern => 0.54,
            Preview::Grass(g) if g.design.single().is_none() => 0.68,
            Preview::Grass(_) | Preview::Herb(_) => 0.32,
        };
        self.yaw = if matches!(preview, Preview::Grass(_)) {
            0.78
        } else {
            -0.42
        };
        if matches!(preview,Preview::Grass(g) if g.design.single().is_some()) {
            self.zoom = 1.92;
        }
        let middle = woodland.map_or(preview.height() * 0.5, |c| c.center.y());
        self.pan = [0., middle / self.meters];
    }

    pub fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let forward = Vec3::new(-sy * cp, -sp, -cy * cp);
        let right = Vec3::new(cy, 0., -sy);
        (forward, right, right.cross(forward))
    }
}

pub struct Editor {
    pub site_visible: bool,
    pub meadow: super::meadow::View,
    pub studio: Studio,
    pub mode: Mode,
    pub lighting: Lighting,
    pub lod: usize,
    pub tab: Tab,
    pub comparing: bool,
    pub wind: bool,
    pub orbit: Orbit,
    pub entry: Option<(Option<Field>, String)>,
    pub status: String,
    pub dirty: bool,
    pub cursor: [f32; 2],
    pub hover: Option<Action>,
    pub output: PathBuf,
    pub project: Option<sashiko_asset_library::DesignEdit>,
    drag: Option<Drag>,
    fit_next: bool,
}

impl Editor {
    pub fn new(studio: Studio, output: PathBuf) -> Self {
        let mut orbit = Orbit::default();
        orbit.fit(&studio.preview);
        Self {
            meadow: super::meadow::View::new(&studio.preview),
            site_visible: true,
            studio,
            orbit,
            output,
            project: None,
            mode: Mode::Tree,
            lighting: Lighting::Day,
            lod: 0,
            tab: Tab::Form,
            comparing: false,
            wind: false,
            entry: None,
            status: String::new(),
            dirty: true,
            drag: None,
            cursor: [0.; 2],
            hover: None,
            fit_next: false,
        }
    }

    pub fn shown(&self) -> &Arc<Preview> {
        if self.comparing {
            &self.studio.reference
        } else {
            &self.studio.preview
        }
    }

    pub fn in_field(&self) -> bool {
        self.meadow.prairie
            && matches!(self.shown().as_ref(),Preview::Grass(g) if g.levels.is_some())
            && self.mode == Mode::Tree
    }

    pub fn display_lod(&self) -> usize {
        if matches!(self.shown().as_ref(), Preview::Pine(_)) {
            return 0;
        }
        if self.mode == Mode::Tree && self.shown().canopy().is_some() {
            if self.lod == 7 && self.shown().tree().is_none_or(|t| !t.maps.woodland)
                || self.lod == 6 && self.shown().lobes().is_none()
            {
                0
            } else {
                self.lod
            }
        } else {
            self.lod.min(2)
        }
    }

    fn follow_patch(&mut self) {
        if self.orbit.fixed_patch {
            let shown = self.shown().clone();
            if let Preview::Pine(p) = shown.as_ref() {
                self.orbit.orient(&p.model);
            }
        }
    }

    pub fn poll(&mut self) -> Result<()> {
        if self.studio.poll()? {
            if let Preview::Grass(g) = self.studio.preview.as_ref()
                && g.design.single().is_some()
            {
                self.meadow.species = g.design.single().unwrap();
            }
            if self.fit_next {
                self.mode = Mode::Tree;
                self.orbit.fit(&self.studio.preview);
                self.fit_next = false;
            } else if !self.comparing {
                self.follow_patch();
            }
            self.dirty = true;
        }
        Ok(())
    }

    pub fn report(&mut self, error: impl std::fmt::Display) {
        eprintln!("vegetation: {error}");
        self.status = format!("!  {error}");
        self.dirty = true;
    }

    pub fn open(&mut self, path: PathBuf) -> Result<()> {
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("tree"))
        {
            self.studio.reference_tree(&path)?;
            self.comparing = true;
            self.mode = Mode::Tree;
            self.orbit.fit(&self.studio.reference);
            self.drag = None;
            self.entry = None;
            self.dirty = true;
            self.status = "取り込み木を A に表示中   /   Space で編集側 B に戻る".into();
            return Ok(());
        }
        self.change(read_file(&path)?, false, true)?;
        self.drag = None;
        self.entry = None;
        self.status = "設定を読み込みました".into();
        Ok(())
    }

    pub(super) fn change(&mut self, d: Document, merge: bool, fit: bool) -> Result<bool> {
        let changed = self.studio.change(d, merge)?;
        self.comparing = false;
        self.dirty = true;
        self.status.clear();
        if changed {
            self.fit_next |= fit;
        }
        Ok(changed)
    }

    pub fn activate(&mut self, action: Action, area: Rect, button: MouseButton) -> Result<()> {
        use Action::*;
        self.dirty = true;
        self.entry = None;
        self.drag = None;
        self.status.clear();
        let mut d = self.studio.document().clone();
        if self.comparing && matches!(action, Save | Export | CookPine) {
            return Err("編集側 B に戻してください".into());
        }
        match action {
            Woodland(species) => {
                let mut preset = species.design();
                preset.seed = d.seed();
                self.tab = self::Tab::Form;
                self.change(Document::Woodland(preset), false, true)?;
            }
            Master | MeadowPine => {
                use sashiko_vegetation_cook::tree::pine::Design;
                let preset = if action == MeadowPine {
                    Design::meadow()
                } else {
                    Design {
                        seed: d.seed(),
                        ..Default::default()
                    }
                };
                self.tab = self::Tab::Form;
                self.change(Document::Pine(preset), false, true)?;
            }
            Frame(frame) => {
                let shown = self.shown().clone();
                if let Preview::Pine(p) = shown.as_ref() {
                    self.orbit.frame(frame, &p.model);
                }
            }
            Wet => self.meadow.values[0] = 1. - self.meadow.values[0],
            Cloud => self.meadow.cloud = !self.meadow.cloud,
            SiteVisible => self.site_visible = !self.site_visible,
            Grass(super::meadow::Command::Response(i)) => {
                self.drag = Some(Drag::Response(i, area, false));
                self.motion(self.cursor, 1.)?;
            }
            Grass(super::meadow::Command::Climate(i)) => {
                self.drag = Some(Drag::Climate(i, area));
                self.motion(self.cursor, 1.)?;
            }
            Grass(c) => self.grass(c)?,
            Canvas
                if button == MouseButton::Left
                    && self.meadow.tab == 7
                    && self.meadow.test.is_some()
                    && self.meadow.gpu =>
            {
                let size = [area.max[0], area.max[1] + 76.];
                self.meadow.click = Some([self.cursor[0] / size[0], self.cursor[1] / size[1]]);
                self.meadow.action += 1;
            }
            Canvas => self.drag = Some(Drag::Orbit(button != MouseButton::Left)),
            Slide(f) | Curve(f) => {
                self.drag = Some(Drag::Adjust(f, area, matches!(action, Curve(_)), false));
                self.motion(self.cursor, 1.)?;
            }
            Edit(field) => self.entry = Some((field, String::new())),
            Undo | Redo => {
                self.comparing = false;
                let previous = std::mem::discriminant(&d);
                self.studio.step(action == Redo)?;
                self.fit_next = previous != std::mem::discriminant(self.studio.document())
                    || matches!(d, Document::Herb(_));
            }
            Tab(t) => self.tab = t,
            Mode(m) => {
                if m.available(self.shown()) {
                    self.mode = m
                }
            }
            Light(light) => self.lighting = light,
            Lod(n) => {
                if n > 2 {
                    self.mode = self::Mode::Tree;
                }
                self.lod = n;
            }
            Reset if self.in_field() => self.meadow.walk = Default::default(),
            Reset => {
                let shown = self.shown().clone();
                self.orbit.fit(&shown);
            }
            Pin => {
                self.studio.reference = self.studio.current()?.clone();
                self.comparing = false;
                self.status = "現在の形を A に記録しました".into();
            }
            Compare => {
                let framing = |p: &Preview| match p {
                    Preview::Grass(_)
                    | Preview::Tree(_)
                    | Preview::Pine(_)
                    | Preview::Imported(_) => None,
                    Preview::Herb(h) => Some((h.asset.kind(), h.asset.is_patch())),
                };
                let imported = matches!(self.studio.reference.as_ref(), Preview::Imported(_));
                let before = framing(self.shown());
                self.comparing = !self.comparing;
                if (imported
                    && !(self.studio.preview.lobes().is_some()
                        && self.studio.reference.lobes().is_some()))
                    || matches!(self.studio.reference.as_ref(), Preview::Pine(_))
                        != matches!(self.studio.preview.as_ref(), Preview::Pine(_))
                    || before != framing(self.shown())
                    || matches!(self.studio.reference.as_ref(), Preview::Grass(_))
                        != matches!(self.studio.preview.as_ref(), Preview::Grass(_))
                {
                    let p = self.shown().clone();
                    self.orbit.fit(&p);
                    self.mode = Default::default();
                } else {
                    if !self.mode.available(self.shown()) {
                        self.mode = Default::default();
                    }
                    self.follow_patch();
                }
            }
            Save => {
                if self.project.is_some() && matches!(d, Document::Pine(_)) {
                    return Err("原木は独立した設計として保存してください".into());
                }
                if self.project.is_some()
                    && let Document::Grass(g) = self.studio.document()
                    && self.meadow.initial.is_some_and(|plot| plot != g.plot)
                {
                    return Err("別の草種は対応するプロジェクトで保存してください".into());
                }
                self.studio.current()?;
                if let Some(edit) = &mut self.project
                    && let Document::Grass(grass) = self.studio.document()
                {
                    self.status = self.meadow.save_grass(edit, grass)?.into();
                    return Ok(());
                }
                self.studio.save(&self.output)?;
                if let Some(edit) = &mut self.project {
                    edit.save(serde_json::to_value(self.studio.document())?)?;
                    self.status = "プロジェクトの植生素材を更新しました".into();
                } else {
                    self.status = "design.json に保存しました".into();
                }
            }
            Load => {
                if let Some(root) = &self.meadow.library
                    && let Some(id) = &self.meadow.key
                {
                    let (design, edit) = sashiko_asset_library::DesignEdit::snapshot(root, id)?;
                    self.project = Some(edit);
                    self.change(serde_json::from_value(design)?, false, true)?;
                } else {
                    self.open(self.output.join("design.json"))?;
                }
            }
            CookPine => {
                let Preview::Pine(p) = self.studio.current()?.as_ref() else {
                    return Err("アカマツ原木を開いてください".into());
                };
                crate::export::game::write(&self.output.join("game"), &p.design, &p.maps)?;
                self.status = "game に通常 3 段と接写用の樹皮を出力しました".into();
            }
            Export => {
                self.studio.export(&self.output)?;
                self.status = if matches!(
                    self.studio.preview.as_ref(),
                    Preview::Grass(_) | Preview::Pine(_)
                ) {
                    "高精細 glTF を出力しました"
                } else if self.studio.preview.canopy().is_some() {
                    "glTF 3 段階と model.tree を出力しました"
                } else {
                    "glTF 3 段階を出力しました"
                }
                .into();
            }
            Wind => self.wind = !self.wind,
            Patch(patch) => {
                if let Document::Herb(h) = &mut d {
                    h.patch = patch;
                    self.change(d, false, true)?;
                }
            }
            Herb(kind) => {
                let mut preset = kind.design()?;
                preset.seed = d.seed();
                self.change(Document::Herb(preset), false, true)?;
            }
            Species(species) => {
                let mut preset = species.design()?;
                preset.growth.seed = d.seed();
                if let Document::Tree(t) = d {
                    preset.environment = t.environment;
                }
                self.change(Document::Tree(Box::new(preset)), false, true)?;
            }
            Stand(stand) => {
                let mut preset = stand.design()?;
                preset.growth.seed = d.seed();
                if let Document::Tree(t) = d {
                    preset.environment.sun = t.environment.sun;
                    preset.environment.obstacles = t.environment.obstacles;
                }
                self.change(Document::Tree(Box::new(preset)), false, true)?;
            }
            Transfer(_) | Site(_) | Model(_) => {
                if let Document::Tree(t) = &mut d {
                    match action {
                        Transfer(n) => t.species.leaf_normals = n,
                        Site(h) => t.environment.habitat = h,
                        Model(m) => t.growth.simulation = m,
                        _ => unreachable!(),
                    }
                    self.change(d, false, false)?;
                }
            }
            Next => {
                d.set_seed(d.seed().wrapping_add(1));
                self.change(d, false, false)?;
            }
        }
        Ok(())
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    pub fn motion(&mut self, point: [f32; 2], height: f32) -> Result<()> {
        let [x, y] = std::mem::replace(&mut self.cursor, point);
        match self.drag {
            Some(Drag::Response(i, area, merge)) => {
                let mut d = self.studio.document().clone();
                if let Document::Grass(g) = &mut d {
                    let t = ((point[0] - area.min[0]) / area.size()[0]).clamp(0., 1.);
                    let (lo, hi) = sashiko_vegetation_cook::grass::GrassResponse::LIMITS[i];
                    g.response[self.meadow.species].0[i] = lo + t * (hi - lo);
                    if self.change(d, merge, false)? {
                        self.drag = Some(Drag::Response(i, area, true));
                    }
                }
            }
            Some(Drag::Climate(i, area)) => {
                self.change_climate(i, (point[0] - area.min[0]) / area.size()[0])
            }
            Some(Drag::Orbit(pan)) => {
                let (dx, dy) = (point[0] - x, point[1] - y);
                if self.in_field() {
                    self.meadow.walk.drag(dx, dy, pan);
                    return Ok(());
                }
                let o = &mut self.orbit;
                if pan {
                    let scale = 1.35 / (height * o.zoom);
                    o.pan[0] -= dx * scale;
                    o.pan[1] += dy * scale;
                } else {
                    o.fixed_patch = false;
                    o.yaw -= dx * 0.008;
                    let min_pitch = if o.framing.is_bark() { -1.46 } else { -0.32 };
                    o.pitch = (o.pitch + dy * 0.007).clamp(min_pitch, 1.46);
                }
            }
            Some(Drag::Adjust(f, r, vertical, merge)) => {
                let ratio = if vertical {
                    (r.max[1] - point[1]) / r.size()[1]
                } else {
                    (point[0] - r.min[0]) / r.size()[0]
                };
                let mut d = self.studio.document().clone();
                f.set(&mut d, f.range().value(ratio))?;
                if self.change(d, merge, false)? {
                    self.drag = Some(Drag::Adjust(f, r, vertical, true));
                }
            }
            None => {}
        }
        Ok(())
    }

    pub fn key(&mut self, code: KeyCode, ctrl: bool, text: &str) -> Result<()> {
        use Action::*;
        use KeyCode::*;
        if let Some((field, value)) = &mut self.entry {
            self.dirty = true;
            match code {
                Escape => self.entry = None,
                Backspace => {
                    value.pop();
                }
                Enter | NumpadEnter => {
                    let mut d = self.studio.document().clone();
                    match field {
                        Some(f) => f.set(&mut d, value.parse()?)?,
                        None => d.set_seed(value.parse()?),
                    }
                    self.change(d, false, false)?;
                    self.entry = None;
                }
                _ if value.len() < 20 => value.extend(
                    text.chars()
                        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')),
                ),
                _ => {}
            }
            return Ok(());
        }
        if !ctrl
            && code == KeyY
            && let Document::Grass(g) = self.studio.document()
            && let Some(season) = g.season()
        {
            use sashiko_vegetation_cook::grass::Season;
            let next = match season {
                Season::Summer => Season::Autumn,
                Season::Autumn => Season::Summer,
            };
            return self.activate(
                Grass(super::meadow::Command::SetSeason(next)),
                Rect::UNIT,
                MouseButton::Left,
            );
        }
        if !ctrl && matches!(self.shown().as_ref(), Preview::Grass(g) if g.levels.is_some()) {
            use super::meadow::Command;
            let action = match code {
                KeyG => Some(Grass(Command::Prairie)),
                KeyV => Some(Grass(Command::Paint)),
                KeyU => Some(Grass(Command::Gpu)),
                KeyI if self.in_field() => Some(Grass(Command::Isolate)),
                Digit0 => Some(Grass(Command::Automatic)),
                KeyP => Some(Pin),
                KeyA if self.in_field() => return Ok(()),
                _ => [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6]
                    .iter()
                    .position(|&c| code == c)
                    .map(|i| Grass(Command::Stage(i))),
            };
            if let Some(a) = action {
                return self.activate(a, Rect::UNIT, MouseButton::Left);
            }
        }
        if !ctrl && matches!(self.shown().as_ref(), Preview::Pine(_)) {
            let action = match code {
                KeyW => Some(Wind),
                KeyR => Some(Wet),
                KeyC => Some(Cloud),
                KeyB => Some(SiteVisible),
                Digit8 => Some(Frame(Framing::BarkFace)),
                Digit9 => Some(Frame(Framing::BarkOblique)),
                Digit0 => Some(Frame(Framing::BarkEdge)),
                _ => [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7]
                    .iter()
                    .position(|&key| key == code)
                    .map(|i| Frame(Framing::ALL[i])),
            };
            if let Some(action) = action {
                return self.activate(action, Rect::UNIT, MouseButton::Left);
            }
        }
        let action = match (ctrl, code) {
            (true, KeyZ) => Action::Undo,
            (true, KeyY) => Redo,
            (true, KeyS) => Save,
            (true, KeyO) => Load,
            (true, KeyE) => Export,
            (true, KeyG) if matches!(self.studio.document(), Document::Pine(_)) => CookPine,
            (false, KeyF) => Reset,
            (false, KeyA) => Pin,
            (false, Space) => Compare,
            (false, KeyN) => Next,
            (false, KeyL) => Light(self.lighting.next()),
            (false, Digit1) => Lod(0),
            (false, Digit8) if self.shown().tree().is_some_and(|t| t.maps.woodland) => Lod(7),
            (false, Digit7) if self.shown().lobes().is_some() => Lod(6),
            (false, Digit2) => Lod(1),
            (false, Digit3) => Lod(2),
            (false, Digit4) if self.shown().canopy().is_some() => Lod(3),
            (false, Digit5) if self.shown().canopy().is_some() => Lod(4),
            (false, Digit6) if self.shown().canopy().is_some() => Lod(5),
            _ => return Ok(()),
        };
        self.activate(action, Rect::UNIT, MouseButton::Left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::tests::{fixture, settle};
    use std::fs;

    #[test]
    fn fitting_another_plant_leaves_the_bark_controls_behind() -> Result<()> {
        let studio = fixture()?;
        let mut orbit = Orbit {
            framing: Framing::BarkEdge,
            fixed_patch: true,
            ..Default::default()
        };
        orbit.fit(&studio.preview);
        assert_eq!(orbit.framing, Framing::Whole);
        assert!(!orbit.fixed_patch);
        Ok(())
    }

    #[test]
    fn silvergrass_shortcut_rebuilds_material_and_gpu_stand_and_supports_undo() -> Result<()> {
        use sashiko_vegetation_cook::grass::{GrassDesign, Season, lod::package::Prototype};
        let mut d = GrassDesign::preset("susuki-summer").unwrap();
        d.stand.side = 1.;
        d.plants[1].bloom = 1.;
        let mut e = Editor::new(
            crate::studio::tests::grass_fixture(d.clone())?,
            PathBuf::new(),
        );
        let original = e.shown().clone();
        e.key(KeyCode::KeyY, false, "")?;
        settle(&mut e.studio)?;
        let (Preview::Grass(a), Preview::Grass(b)) = (original.as_ref(), e.shown().as_ref()) else {
            unreachable!()
        };
        assert_eq!(b.design.season(), Some(Season::Autumn));
        assert!(!Arc::ptr_eq(&a.maps, &b.maps));
        assert!(b.mesh.height > a.mesh.height);
        Prototype::read(&b.preview(b.levels.as_ref().unwrap(), false)?)?;
        e.key(KeyCode::KeyZ, true, "")?;
        settle(&mut e.studio)?;
        assert_eq!(e.studio.document(), &Document::Grass(Box::new(d)));
        Ok(())
    }

    #[test]
    fn paired_stands_keep_their_seasons_without_overwriting_an_independent_edit() -> Result<()> {
        use sashiko_asset_library::DesignEdit;
        use sashiko_vegetation_cook::grass::{GrassDesign, Season};
        let root = std::env::temp_dir().join(format!("paired-grass-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let mut summer = GrassDesign::preset("susuki-summer").unwrap();
        summer.stand.side = 1.;
        let mut autumn = summer.clone();
        autumn.set_season(Season::Autumn)?;
        let data = serde_json::json!({"version":2,"materials":{
            "susuki-summer":{"version":1,"kind":"grass-stand","id":"susuki-summer","images":{},"design":summer},
            "susuki-autumn":{"version":1,"kind":"grass-stand","id":"susuki-autumn","images":{},"design":autumn}
        }});
        fs::write(root.join("library.json"), serde_json::to_vec(&data)?)?;
        let mut e = Editor::new(
            crate::studio::tests::grass_fixture(summer.clone())?,
            root.clone(),
        );
        let key = "susuki-summer";
        let other = "susuki-autumn";
        e.meadow.library = Some(root.clone());
        e.meadow.key = Some(key.into());
        let mut guard = DesignEdit::open(&root, key)?;
        let read = |id| -> Result<GrassDesign> {
            Ok(serde_json::from_value(DesignEdit::snapshot(&root, id)?.0)?)
        };
        autumn.seed += 1;
        e.meadow.save_grass(&mut guard, &autumn)?;
        summer.seed = autumn.seed;
        assert_eq!(read(key)?, summer);
        assert_eq!(read(other)?, autumn);
        autumn.stand.density = 0.6;
        DesignEdit::open(&root, other)?.save(serde_json::to_value(&autumn)?)?;
        summer.seed += 1;
        e.meadow.save_grass(&mut guard, &summer)?;
        assert_eq!(read(key)?, summer);
        assert_eq!(read(other)?, autumn);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn stand_keeps_its_snapshot_until_the_comparison_is_saved() -> Result<()> {
        use crate::desktop::meadow::Command;
        use sashiko_asset_library::DesignEdit;
        use sashiko_vegetation_cook::grass::GrassDesign;
        let root = std::env::temp_dir().join(format!("grass-project-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let mut source = GrassDesign::preset("noshiba").unwrap();
        let mut original = GrassDesign::preset("turf").unwrap();
        original.lod[2].retention = Some(0.55);
        let data = serde_json::json!({"version":2,"materials":{
            "noshiba":{"version":1,"kind":"grass-reference","id":"noshiba","images":{},"design":source},
            "turf":{"version":1,"kind":"grass-stand","id":"turf","images":{},"design":original}
        }});
        fs::write(root.join("library.json"), serde_json::to_vec(&data)?)?;
        let mut e = Editor::new(
            crate::studio::tests::grass_fixture(original.clone())?,
            root.clone(),
        );
        e.meadow.library = Some(root.clone());
        press(&mut e, Action::Grass(Command::Preset(2)))?;
        let mut other = DesignEdit::open(&root, "turf")?;
        source.plants[0].length *= 1.2;
        source.seed += 1;
        DesignEdit::open(&root, "noshiba")?.save(serde_json::to_value(&source)?)?;
        let read = || -> Result<GrassDesign> {
            Ok(serde_json::from_value(
                DesignEdit::snapshot(&root, "turf")?.0,
            )?)
        };
        assert_eq!(read()?, original);
        press(&mut e, Action::Grass(Command::Update(0)))?;
        settle(&mut e.studio)?;
        press(&mut e, Action::Compare)?;
        let Preview::Grass(a) = e.shown().as_ref() else {
            unreachable!()
        };
        assert_eq!(a.design, original);
        assert!(press(&mut e, Action::Save).is_err());
        press(&mut e, Action::Undo)?;
        settle(&mut e.studio)?;
        assert_eq!(
            e.studio.document(),
            &Document::Grass(Box::new(original.clone()))
        );
        press(&mut e, Action::Redo)?;
        settle(&mut e.studio)?;
        assert_eq!(read()?, original);
        press(&mut e, Action::Save)?;
        let accepted = read()?;
        assert_eq!(accepted.plants[0].revision, 2);
        assert_eq!(accepted.plants[0].seed, source.seed);
        assert_eq!(accepted.plants[0].length, source.plants[0].length);
        assert_eq!(accepted.plants[1], original.plants[1]);
        assert_eq!(accepted.lod, original.lod);
        assert!(other.save(serde_json::to_value(original)?).is_err());
        press(&mut e, Action::Next)?;
        press(&mut e, Action::Load)?;
        settle(&mut e.studio)?;
        assert_eq!(e.studio.document(), &Document::Grass(Box::new(accepted)));
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn tuning_one_lod_reuses_others_and_returns_to_automatic() -> Result<()> {
        use super::super::meadow::Command;
        use sashiko_vegetation_cook::grass::{GrassDesign, lod::Knob};
        let original = GrassDesign::preset("turf").unwrap();
        let mut e = Editor::new(
            crate::studio::tests::grass_fixture(original.clone())?,
            PathBuf::new(),
        );
        let levels = |e: &Editor| {
            let Preview::Grass(g) = e.shown().as_ref() else {
                unreachable!()
            };
            g.levels.as_ref().unwrap().clone()
        };
        let first = levels(&e);
        press(&mut e, Action::Grass(Command::Stage(1)))?;
        let mut doc = e.studio.document().clone();
        Field::GrassLod(Knob::Retention, 1).set(&mut doc, 0.31)?;
        e.change(doc, false, false)?;
        settle(&mut e.studio)?;
        let second = levels(&e);
        assert!(Arc::ptr_eq(&first.projected, &second.projected));
        for i in 0..6 {
            assert_eq!(Arc::ptr_eq(&first.layers[i], &second.layers[i]), i != 1);
        }
        assert!(second.layers[1].triangles() < first.layers[1].triangles());
        let mut doc = e.studio.document().clone();
        Field::GrassLod(Knob::Fade, 1).set(&mut doc, 0.22)?;
        e.change(doc, false, false)?;
        settle(&mut e.studio)?;
        assert!(Arc::ptr_eq(&levels(&e), &second));
        press(&mut e, Action::Grass(Command::ResetLod(Some(Knob::Fade))))?;
        settle(&mut e.studio)?;
        press(&mut e, Action::Grass(Command::ResetLod(None)))?;
        settle(&mut e.studio)?;
        assert_eq!(e.studio.document(), &Document::Grass(Box::new(original)));
        press(&mut e, Action::Grass(Command::Tab(7)))?;
        e.cursor = [0.65, 0.];
        press(&mut e, Action::Grass(Command::Response(2)))?;
        e.release();
        settle(&mut e.studio)?;
        let Document::Grass(d) = e.studio.document() else {
            unreachable!()
        };
        assert!((d.response[e.meadow.species].0[2] - 10.1).abs() < 0.001);
        press(&mut e, Action::Undo)?;
        settle(&mut e.studio)?;
        press(&mut e, Action::Grass(Command::Prairie))?;
        assert!(e.in_field() && e.meadow.automatic);
        e.key(KeyCode::Digit6, false, "")?;
        assert_eq!(e.meadow.level, 5);
        assert!(!e.meadow.automatic);
        e.key(KeyCode::KeyI, false, "")?;
        assert!(e.meadow.isolate);
        e.key(KeyCode::Digit0, false, "")?;
        assert!(e.meadow.automatic && !e.meadow.isolate);
        Ok(())
    }

    fn press(e: &mut Editor, a: Action) -> Result<()> {
        e.activate(a, Rect::UNIT, MouseButton::Left)
    }

    #[test]
    fn imported_woodland_keeps_the_six_volumes_and_auto_selection() -> Result<()> {
        use sashiko_vegetation_cook::{
            cook::{TreeSource, cook_tree},
            tree::woodland::Species,
        };
        let root = std::env::temp_dir().join(format!(
            "woodland-reader-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let design = Document::Woodland(Species::Yamatsutsuji.design());
        let mut e = Editor::new(Studio::new(design, PathBuf::new())?, root.clone());
        let original = e.studio.preview.clone();
        let specimen = original.tree().unwrap();
        let tree = cook_tree(TreeSource::Generated(
            &specimen.asset,
            specimen.maps.surfaces(),
        ))?;
        let file = root.join("yama-42.tree");
        let mut bytes = tree.encode_woodland(&specimen.tree.specimen().unwrap().library)?;
        assert!(bytes.starts_with(b"STW2"));
        fs::write(&file, &bytes)?;
        bytes[..4].copy_from_slice(b"STW1");
        assert!(sashiko::vegetation::model::CookedTree::decode(&bytes).is_err());
        let bank = specimen
            .maps
            .layers()
            .into_iter()
            .flat_map(|map| map.mips())
            .collect::<Vec<_>>();
        assert!(e.open(file.clone()).is_err());
        assert!(Arc::ptr_eq(e.shown(), &original));
        fs::write(root.join("yama.foliage"), &bank)?;
        e.open(file.clone())?;
        assert!(e.shown().lobes().is_some());
        assert_eq!(e.shown().lobes(), original.lobes());
        assert_eq!(e.shown().canopy(), original.canopy());
        let archive = e.shown().clone();
        let mut comparison = Orbit::default();
        comparison.fit(&original);
        assert_eq!(e.orbit.meters, comparison.meters);
        assert_eq!(e.orbit.pan, comparison.pan);
        assert_eq!(archive.height(), original.height());
        for view in ["detail", "tip", "crown"] {
            let framing = |editor: &mut Editor| {
                super::super::frame_plant(editor, view);
                (editor.orbit.meters, editor.orbit.pan, editor.orbit.zoom)
            };
            let imported = framing(&mut e);
            press(&mut e, Action::Compare)?;
            assert_eq!(framing(&mut e), imported, "{view}");
            press(&mut e, Action::Compare)?;
        }
        super::super::frame_plant(&mut e, "whole");
        for (i, code) in [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
        ]
        .into_iter()
        .enumerate()
        {
            e.key(code, false, "")?;
            assert_eq!(e.display_lod(), i);
        }
        e.key(KeyCode::Digit8, false, "")?;
        assert_eq!(e.display_lod(), 6);
        e.orbit.zoom = 2.;
        e.orbit.yaw = 1.27;
        press(&mut e, Action::Compare)?;
        assert!(Arc::ptr_eq(e.shown(), &original));
        assert_eq!((e.orbit.zoom, e.orbit.yaw), (2., 1.27));
        e.key(KeyCode::Digit8, false, "")?;
        assert_eq!(e.display_lod(), 7);
        press(&mut e, Action::Mode(Mode::Skeleton))?;
        assert_eq!(e.mode, Mode::Skeleton);
        press(&mut e, Action::Compare)?;
        assert_eq!(e.mode, Mode::Tree);
        assert!(Arc::ptr_eq(e.shown(), &archive));
        assert_eq!(e.display_lod(), 0);
        fs::write(file.with_extension("foliage"), b"short")?;
        assert!(e.open(file).is_err());
        assert!(Arc::ptr_eq(e.shown(), &archive));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn imported_snapshot_and_extended_lods_leave_the_editable_document_untouched() -> Result<()> {
        let mut e = Editor::new(fixture()?, PathBuf::new());
        let path =
            std::env::temp_dir().join(format!("forest-reference-{}.tree", std::process::id()));
        let original = e.studio.preview.clone();
        let t = original.tree().unwrap();
        use sashiko_vegetation_cook::cook::{TreeSource, cook_tree};
        let cooked = cook_tree(TreeSource::Generated(&t.asset, t.maps.surfaces()))?;
        fs::write(&path, cooked.encode())?;
        e.open(path.clone())?;
        assert!(
            matches!(e.shown().as_ref(), Preview::Imported(t) if t.model == cooked && t.woodland.is_none())
        );
        assert!(press(&mut e, Action::Save).is_err());
        for (i, key) in [KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6]
            .into_iter()
            .enumerate()
        {
            e.key(key, false, "")?;
            assert_eq!(e.display_lod(), i + 3);
        }
        press(&mut e, Action::Mode(Mode::Wire))?;
        assert_eq!(e.display_lod(), 2);
        let imported = e.shown().clone();
        fs::write(&path, b"bad snapshot")?;
        assert!(e.open(path.clone()).is_err());
        assert!(Arc::ptr_eq(&imported, e.shown()));
        fs::remove_file(path)?;
        press(&mut e, Action::Compare)?;
        assert!(Arc::ptr_eq(&original, e.shown()));
        assert!(e.studio.current()?.matches(e.studio.document()));
        Ok(())
    }

    #[test]
    fn changing_stand_preserves_seed_and_is_undoable() -> Result<()> {
        let mut e = Editor::new(fixture()?, PathBuf::new());
        let before = e.studio.document().clone();
        press(&mut e, Action::Stand(SugiStand::Dense))?;
        let (Document::Tree(applied), Document::Tree(tree)) = (e.studio.document(), &before) else {
            unreachable!()
        };
        assert_eq!(applied.growth.seed, tree.growth.seed);
        assert_eq!(applied.environment.sun, tree.environment.sun);
        assert_eq!(applied.environment.habitat, Habitat::Forest);
        assert_eq!(applied.species, SugiStand::Dense.design()?.species);
        press(&mut e, Action::Undo)?;
        assert_eq!(e.studio.document(), &before);
        Ok(())
    }

    #[test]
    fn edit_patch_and_undo_back_to_tree() -> Result<()> {
        use sashiko_vegetation_cook::herb::Parameter;
        let mut e = Editor::new(fixture()?, PathBuf::new());
        let original = e.studio.document().clone();
        press(&mut e, Action::Herb(HerbKind::Fern))?;
        press(&mut e, Action::Patch(true))?;
        press(
            &mut e,
            Action::Edit(Some(Field::Herb(Parameter::Height, HerbKind::Fern))),
        )?;
        e.key(KeyCode::Digit1, false, "0.812")?;
        e.key(KeyCode::Enter, false, "")?;
        settle(&mut e.studio)?;
        let Preview::Herb(p) = e.shown().as_ref() else {
            panic!()
        };
        assert_eq!(p.plant.design().height, 0.812);
        assert!(p.plant.design().patch && p.asset.shadow.is_some());
        assert_eq!(p.plant.design().seed, original.seed());
        for _ in 0..3 {
            press(&mut e, Action::Undo)?;
        }
        settle(&mut e.studio)?;
        assert_eq!(&original, e.studio.document());
        assert!(e.studio.current()?.matches(&original));
        Ok(())
    }
    #[test]
    fn raking_lights_track_the_observer_without_editing_growth() {
        for yaw in [-1.2, 0., 2.] {
            let orbit = Orbit {
                yaw,
                ..Orbit::default()
            };
            let eye = -orbit.axes().0;
            let cosine = |l: Lighting| {
                let [x, y, z] = l.direction(&orbit);
                Vec3::new(x, y, z).dot(eye)
            };
            assert!(cosine(Lighting::Front) > 0.9);
            assert!(cosine(Lighting::Side).abs() < 1e-5_f32);
            assert!(cosine(Lighting::Back) < -0.9);
        }
    }

    #[test]
    fn edits_preserve_exact_seeds_and_protect_saved_work() -> Result<()> {
        let out = std::env::temp_dir().join(format!("tree-editor-{}", std::process::id()));
        fs::create_dir(&out)?;
        let mut e = Editor::new(fixture()?, out.clone());
        press(&mut e, Action::Edit(Some(Field::Age)))?;
        e.key(KeyCode::Digit0, false, "0")?;
        assert!(e.key(KeyCode::Enter, false, "").is_err());
        assert!(e.entry.is_some());
        e.key(KeyCode::Escape, false, "")?;

        press(&mut e, Action::Edit(None))?;
        e.key(KeyCode::Digit1, false, &u64::MAX.to_string())?;
        e.key(KeyCode::Enter, false, "")?;
        assert!(press(&mut e, Action::Save).is_err());
        assert!(press(&mut e, Action::Export).is_err());
        assert!(press(&mut e, Action::CookPine).is_err());
        settle(&mut e.studio)?;
        e.key(KeyCode::KeyS, true, "")?;
        let saved = out.join("design.json");
        assert_eq!(read_file(&saved)?.seed(), u64::MAX);

        press(&mut e, Action::Pin)?;
        press(&mut e, Action::Next)?;
        settle(&mut e.studio)?;
        assert_eq!(e.shown().tree().unwrap().design.seed(), 0);
        let camera = (e.orbit.yaw, e.orbit.pan, e.orbit.meters);
        press(&mut e, Action::Compare)?;
        assert_eq!(e.shown().tree().unwrap().design.seed(), u64::MAX);
        assert_eq!((e.orbit.yaw, e.orbit.pan, e.orbit.meters), camera);
        assert!(press(&mut e, Action::Save).is_err());
        assert!(press(&mut e, Action::Export).is_err());

        press(&mut e, Action::Edit(Some(Field::Age)))?;
        e.open(saved.clone())?;
        assert!(e.entry.is_none() && !e.comparing);
        assert_eq!(e.studio.document().seed(), u64::MAX);
        press(&mut e, Action::Undo)?;
        assert_eq!(e.studio.document().seed(), 0);
        settle(&mut e.studio)?;
        press(&mut e, Action::Save)?;
        assert_eq!(read_file(&saved)?.seed(), 0);

        let mut broken = e.studio.document().clone();
        let Document::Tree(t) = &mut broken else {
            unreachable!()
        };
        t.growth.max_segments = 1;
        e.change(broken, false, false)?;
        assert!(settle(&mut e.studio).is_err());
        assert!(press(&mut e, Action::Save).is_err());
        assert!(press(&mut e, Action::Export).is_err());
        assert_eq!(read_file(&saved)?.seed(), 0);
        assert!(!out.join("gltf").exists());
        fs::remove_dir_all(out)?;
        Ok(())
    }

    #[test]
    fn a_drag_remains_one_undoable_change_even_if_it_starts_at_the_current_value() -> Result<()> {
        let mut e = Editor::new(fixture()?, PathBuf::new());
        let original = e.studio.document().clone();
        e.cursor[0] = Field::Age.range().ratio(Field::Age.read(&original));
        press(&mut e, Action::Slide(Field::Age))?;
        e.motion([0.12, 0.], 1.)?;
        e.motion([0.2, 0.], 1.)?;
        e.release();
        assert_ne!(e.studio.document(), &original);
        press(&mut e, Action::Undo)?;
        assert_eq!(e.studio.document(), &original);
        Ok(())
    }
}
