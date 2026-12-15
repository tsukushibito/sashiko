use super::fields::{Field, Tab};
use crate::{
    Result, export, read_design,
    studio::{Preview, Studio},
};
use sashiko_ui::Rect;
use sashiko_vegetation::{Habitat, PRESETS, Simulation, Vec3};
use std::{fs, path::PathBuf, sync::Arc};
use winit::{event::MouseButton, keyboard::KeyCode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Tree,
    Bare,
    Skeleton,
    Exposure,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Species(usize),
    Site(Habitat),
    Tab(Tab),
    Mode(Mode),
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
        self.change(
            read_design(path.to_str().ok_or("invalid file name")?)?,
            false,
            true,
        )?;
        self.status = "設定を読み込みました".into();
        Ok(())
    }

    fn change(&mut self, d: sashiko_vegetation::Design, merge: bool, fit: bool) -> Result<bool> {
        self.comparing = false;
        self.dirty = true;
        self.status.clear();
        let changed = self.studio.change(d, merge)?;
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
        let mut d = self.studio.document.clone();
        let path = self.output.join("design.json");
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
                d.validate()?;
                fs::create_dir_all(&self.output)?;
                let temp = path.with_extension("json.tmp");
                fs::write(&temp, serde_json::to_vec_pretty(&d)?)?;
                fs::rename(temp, path)?;
                self.status = "design.json に保存しました".into();
            }
            Load => self.open(path)?,
            Export => {
                if self.comparing {
                    return Err("編集側 B に戻してください".into());
                }
                let current = self.studio.current()?;
                export::gltf(&self.output.join("gltf"), &d, &current.asset, &current.maps)?;
                self.status = "gltf フォルダに 3 LOD を出力しました".into();
            }
            Species(i) => {
                let mut preset = read_design(PRESETS[i].0)?;
                preset.growth.seed = d.growth.seed;
                preset.environment = d.environment;
                self.change(preset, false, true)?;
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
                let mut d = self.studio.document.clone();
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
                    let mut d = self.studio.document.clone();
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
            (false, Digit1) => Lod(0),
            (false, Digit2) => Lod(1),
            (false, Digit3) => Lod(2),
            _ => return Ok(()),
        };
        self.activate(action, Rect::UNIT, MouseButton::Left)
    }
}
