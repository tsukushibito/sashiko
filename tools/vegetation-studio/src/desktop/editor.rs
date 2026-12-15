use super::fields::{Field, Tab};
use crate::{
    Result, read_file,
    studio::{Preview, Studio},
};
use sashiko_ui::Rect;
use sashiko_vegetation::{Design, Habitat, LeafNormals, Preset, Simulation, SugiStand, Vec3};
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
    Species(Preset),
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
    Adjust(Field, Rect, bool, bool),
}
#[derive(Default)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub meters: f32,
}
impl Orbit {
    pub fn fit(&mut self, preview: &Preview) {
        let mut size = preview.asset.height;
        for s in preview.tree.segments() {
            size = size.max(s.tip.x().hypot(s.tip.z()) * 1.8);
        }
        self.meters = (size + preview.design.species.leaf_span_m * 0.7).max(0.1);
        self.zoom = 1.;
        self.pitch = 0.10;
        self.yaw = -0.42;
        self.pan = [0., preview.asset.height * 0.5 / self.meters];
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
    pub studio: Studio,
    pub mode: Mode,
    pub lighting: Lighting,
    pub lod: usize,
    pub tab: Tab,
    pub comparing: bool,
    pub orbit: Orbit,
    pub entry: Option<(Option<Field>, String)>,
    pub status: String,
    pub dirty: bool,
    pub cursor: [f32; 2],
    pub hover: Option<Action>,
    pub output: PathBuf,
    drag: Option<Drag>,
    fit_next: bool,
}

impl Editor {
    pub fn new(studio: Studio, output: PathBuf) -> Self {
        let mut orbit = Orbit::default();
        orbit.fit(&studio.preview);
        Self {
            studio,
            orbit,
            output,
            mode: Mode::Tree,
            lighting: Lighting::Day,
            lod: 0,
            tab: Tab::Form,
            comparing: false,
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

    pub fn poll(&mut self) -> Result<()> {
        if self.studio.poll()? {
            if self.fit_next {
                self.orbit.fit(&self.studio.preview);
                self.fit_next = false;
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
        self.change(read_file(&path)?, false, true)?;
        self.drag = None;
        self.entry = None;
        self.status = "設定を読み込みました".into();
        Ok(())
    }

    fn change(&mut self, d: Design, merge: bool, fit: bool) -> Result<bool> {
        let changed = self.studio.change(d, merge)?;
        self.comparing = false;
        self.dirty = true;
        self.status.clear();
        if changed {
            self.fit_next = fit;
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
        if self.comparing && matches!(action, Save | Export) {
            return Err("編集側 B に戻してください".into());
        }
        match action {
            Canvas => self.drag = Some(Drag::Orbit(button != MouseButton::Left)),
            Slide(f) | Curve(f) => {
                self.drag = Some(Drag::Adjust(f, area, matches!(action, Curve(_)), false));
                self.motion(self.cursor, 1.)?;
            }
            Edit(field) => self.entry = Some((field, String::new())),
            Undo | Redo => {
                self.comparing = false;
                self.studio.step(action == Redo)?;
            }
            Tab(t) => self.tab = t,
            Mode(m) => self.mode = m,
            Light(light) => self.lighting = light,
            Lod(n) => self.lod = n,
            Reset => {
                let shown = self.shown().clone();
                self.orbit.fit(&shown);
            }
            Pin => {
                self.studio.reference = self.studio.current()?.clone();
                self.comparing = false;
                self.status = "現在の樹形を A に記録しました".into();
            }
            Compare => self.comparing = !self.comparing,
            Save => {
                self.studio.save(&self.output)?;
                self.status = "design.json に保存しました".into();
            }
            Load => self.open(self.output.join("design.json"))?,
            Export => {
                self.studio.export(&self.output)?;
                self.status = "gltf フォルダに 3 LOD を出力しました".into();
            }
            Species(species) => {
                let mut preset = species.design()?;
                preset.growth.seed = d.growth.seed;
                preset.environment = d.environment;
                self.change(preset, false, true)?;
            }
            Stand(stand) => {
                let mut preset = stand.design()?;
                preset.growth.seed = d.growth.seed;
                preset.environment.sun = d.environment.sun;
                preset.environment.obstacles = d.environment.obstacles;
                self.change(preset, false, true)?;
            }
            Transfer(normals) => {
                d.species.leaf_normals = normals;
                self.change(d, false, false)?;
            }
            Site(h) => {
                d.environment.habitat = h;
                self.change(d, false, false)?;
            }
            Model(m) => {
                d.growth.simulation = m;
                self.change(d, false, false)?;
            }
            Next => {
                d.growth.seed = d.growth.seed.wrapping_add(1);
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
            Some(Drag::Orbit(pan)) => {
                let (dx, dy) = (point[0] - x, point[1] - y);
                let o = &mut self.orbit;
                if pan {
                    let scale = 1.35 / (height * o.zoom);
                    o.pan[0] -= dx * scale;
                    o.pan[1] += dy * scale;
                } else {
                    o.yaw -= dx * 0.008;
                    o.pitch = (o.pitch + dy * 0.007).clamp(-0.32, 1.46);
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
                        None => d.growth.seed = value.parse()?,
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
        let action = match (ctrl, code) {
            (true, KeyZ) => Action::Undo,
            (true, KeyY) => Redo,
            (true, KeyS) => Save,
            (true, KeyO) => Load,
            (true, KeyE) => Export,
            (false, KeyF) => Reset,
            (false, KeyA) => Pin,
            (false, Space) => Compare,
            (false, KeyN) => Next,
            (false, KeyL) => Light(self.lighting.next()),
            (false, Digit1) => Lod(0),
            (false, Digit2) => Lod(1),
            (false, Digit3) => Lod(2),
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

    fn press(e: &mut Editor, a: Action) -> Result<()> {
        e.activate(a, Rect::UNIT, MouseButton::Left)
    }

    #[test]
    fn changing_stand_preserves_seed_and_is_undoable() -> Result<()> {
        let mut e = Editor::new(fixture()?, PathBuf::new());
        let before = e.studio.document().clone();
        press(&mut e, Action::Stand(SugiStand::Dense))?;
        let applied = e.studio.document();
        assert_eq!(applied.growth.seed, before.growth.seed);
        assert_eq!(applied.environment.sun, before.environment.sun);
        assert_eq!(applied.environment.habitat, Habitat::Forest);
        assert_eq!(applied.species, SugiStand::Dense.design()?.species);
        press(&mut e, Action::Undo)?;
        assert_eq!(e.studio.document(), &before);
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
        settle(&mut e.studio)?;
        e.key(KeyCode::KeyS, true, "")?;
        let saved = out.join("design.json");
        assert_eq!(read_file(&saved)?.growth.seed, u64::MAX);

        press(&mut e, Action::Pin)?;
        press(&mut e, Action::Next)?;
        settle(&mut e.studio)?;
        assert_eq!(e.shown().design.growth.seed, 0);
        let camera = (e.orbit.yaw, e.orbit.pan, e.orbit.meters);
        press(&mut e, Action::Compare)?;
        assert_eq!(e.shown().design.growth.seed, u64::MAX);
        assert_eq!((e.orbit.yaw, e.orbit.pan, e.orbit.meters), camera);
        assert!(press(&mut e, Action::Save).is_err());
        assert!(press(&mut e, Action::Export).is_err());

        press(&mut e, Action::Edit(Some(Field::Age)))?;
        e.open(saved.clone())?;
        assert!(e.entry.is_none() && !e.comparing);
        assert_eq!(e.studio.document().growth.seed, u64::MAX);
        press(&mut e, Action::Undo)?;
        assert_eq!(e.studio.document().growth.seed, 0);
        settle(&mut e.studio)?;
        press(&mut e, Action::Save)?;
        assert_eq!(read_file(&saved)?.growth.seed, 0);

        let mut broken = e.studio.document().clone();
        broken.growth.max_segments = 1;
        e.change(broken, false, false)?;
        assert!(settle(&mut e.studio).is_err());
        assert!(press(&mut e, Action::Save).is_err());
        assert!(press(&mut e, Action::Export).is_err());
        assert_eq!(read_file(&saved)?.growth.seed, 0);
        assert!(!out.join("gltf").exists());
        fs::remove_dir_all(out)?;
        Ok(())
    }

    #[test]
    fn a_drag_remains_one_undoable_change_even_if_it_starts_at_the_current_value() -> Result<()> {
        let mut e = Editor::new(fixture()?, PathBuf::new());
        let original = e.studio.document().clone();
        e.cursor[0] = Field::Age.range().ratio(original.growth.age as f32);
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
