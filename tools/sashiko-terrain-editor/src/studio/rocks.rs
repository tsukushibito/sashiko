//! Editor state only. The canonical constraints and all edits live in the
//! shared terrain document, including operations applied through the CLI.
use super::*;
use sashiko::terrain::{RockKind, RockPose};
use sashiko_world_cook::terrain::{
    BedrockPatch, BrushPath, Geology,
    granite::{PROTOTYPES, RockEdit, RockGuide, RockPin, RockRecipe, RockReserve, RockRule},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tool {
    Select,
    Stamp,
    Move,
    Guide,
    Reserve,
    Strata,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Setting {
    Model,
    Span,
    Step,
    Yaw,
    Tilt,
    Height,
    Size,
    Strike,
    Joint,
    Weather,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Command {
    Tool(Tool),
    Kind(RockKind),
    Geology(Geology),
    Set(Setting, i8),
    Freeze,
    Remove,
    Restore,
    Browse(i8),
    ErasePath,
    UpdatePath,
    Generate,
}

pub(super) struct Palette {
    pub active: bool,
    pub tool: Tool,
    pub kind: RockKind,
    pub marked: Option<u64>,
    pub path: Option<u64>,
    pub model: u16,
    pub span: f32,
    pub step: f32,
    pub geology: Geology,
    pub strike: f32,
    pub joint: f32,
    pub weather: f32,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            active: false,
            tool: Tool::Select,
            kind: RockKind::Block,
            marked: None,
            path: None,
            model: 6,
            span: 1.8,
            step: 3.2,
            geology: Geology::Granite,
            strike: 21.,
            joint: 2.35,
            weather: 0.45,
        }
    }
}

fn available(ids: impl Iterator<Item = u64>) -> Result<u64> {
    ids.filter(|&n| n < 1 << 63)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .filter(|&n| n < 1 << 63)
        .ok_or_else(|| "手置き用の ID を使い切りました".into())
}

impl Palette {
    fn set_kind(&mut self, kind: RockKind) {
        self.kind = kind;
        (self.model, self.span, self.step) = match kind {
            RockKind::Wall => (4, 7., 5.4),
            RockKind::Block => (6, 1.8, 3.2),
            RockKind::Scree => (11, 0.28, 1.1),
        };
    }

    fn pin(&self, id: u64, xz: [f32; 2], y: f32) -> RockPin {
        let d = self.span;
        let (height, depth) = match self.kind {
            RockKind::Wall => (0.91, 0.49),
            RockKind::Block => (0.71, 0.89),
            RockKind::Scree => (0.56, 0.83),
        };
        RockPin {
            id,
            prototype: self.model,
            kind: self.kind,
            pose: RockPose {
                center: Vec3::new(xz[0], y + d * height * 0.1, xz[1]),
                size: Vec3::new(d, d * height, d * depth),
                yaw: 0.,
                tilt: 0.,
            },
        }
    }

    pub fn hint(&self) -> &'static str {
        match self.tool {
            Tool::Select => "クリック  岩を選択    位置や寸法を変更すると手置きに移行",
            Tool::Stamp => "クリック  地面に配置    岩の移動や回転は選択から",
            Tool::Move => "クリック  選択した岩を地面に沿って移動",
            Tool::Guide => "ドラッグ  岩を誘導    ホイール  左右の広がり",
            Tool::Reserve => "ドラッグ  自動配置を除外    固定した岩は残ります",
            Tool::Strata => "ドラッグ  地質と節理を指定    ホイール  半径",
        }
    }
}

impl Editor {
    pub(super) fn recipe(&self) -> Option<&RockRecipe> {
        self.review
            .cook()
            .document()
            .bedrock
            .as_ref()?
            .rocks
            .as_ref()
    }
    pub(super) fn picked(&self) -> Option<RockPin> {
        let id = self.rocks.marked?;
        self.review
            .cook()
            .rocks()?
            .instances
            .iter()
            .find(|p| p.id == id)
            .map(RockPin::from)
    }
    pub(super) fn pinned(&self, id: u64) -> bool {
        self.recipe()
            .is_some_and(|r| r.pins.iter().chain(&r.frozen).any(|v| v.id == id))
    }
    pub(super) fn guides(&self) -> &[RockGuide] {
        self.recipe().map_or(&[], |r| &r.guides)
    }
    pub(super) fn reserves(&self) -> &[RockReserve] {
        self.recipe().map_or(&[], |r| &r.reserves)
    }
    pub(super) fn patches(&self) -> &[BedrockPatch] {
        self.review
            .cook()
            .document()
            .bedrock
            .as_ref()
            .map_or(&[], |r| &r.patches)
    }
    pub(super) fn selected_path(&self) -> Option<&BrushPath> {
        let id = self.rocks.path?;
        match self.rocks.tool {
            Tool::Guide => self.guides().iter().find(|g| g.id == id).map(|p| &p.path),
            Tool::Reserve => self.reserves().iter().find(|g| g.id == id).map(|p| &p.area),
            Tool::Strata => self.patches().iter().find(|g| g.id == id).map(|p| &p.area),
            _ => None,
        }
    }

    pub(super) fn pick_rock(&mut self, s: &Stage, ray: Vec3) {
        let g = &s.rt.ground;
        if let Some((p, at)) = g
            .rocks
            .as_ref()
            .and_then(|r| r.pick(&g.detail, s.rt.lens.eye, ray))
        {
            self.rocks.marked = Some(p.id);
            self.focus = [at.x(), at.z()];
            self.message = format!(
                "岩 {}    位置  {:.2} / {:.2} / {:.2} m",
                p.id,
                p.pose.center.x(),
                p.pose.center.y(),
                p.pose.center.z()
            );
        } else {
            self.rocks.marked = None;
            self.message = "選択を解除しました。岩の見えている面をクリックしてください".into();
        }
        self.dirty = true;
    }

    fn browse(&mut self, dir: i8) -> Result<()> {
        fn cycle<T>(a: &[T], id: impl Fn(&T) -> u64, current: Option<u64>, dir: i8) -> Result<&T> {
            if a.is_empty() {
                return Err("この種類の範囲はまだありません".into());
            }
            let index = match a.iter().position(|p| Some(id(p)) == current) {
                Some(i) => (i as isize + isize::from(dir)).rem_euclid(a.len() as isize) as usize,
                None if dir > 0 => 0,
                None => a.len() - 1,
            };
            Ok(&a[index])
        }
        let current = self.rocks.path;
        let (id, radius) = match self.rocks.tool {
            Tool::Guide => {
                let g = cycle(self.guides(), |p| p.id, current, dir)?;
                let (id, radius, kind, span, step) =
                    (g.id, g.path.radius, g.kind, g.span_m, g.step_m);
                self.rocks.kind = kind;
                self.rocks.span = span;
                self.rocks.step = step;
                (id, radius)
            }
            Tool::Reserve => {
                let g = cycle(self.reserves(), |p| p.id, current, dir)?;
                (g.id, g.area.radius)
            }
            Tool::Strata => {
                let g = cycle(self.patches(), |p| p.id, current, dir)?;
                let (id, radius, geology, strike, joint, weather) = (
                    g.id,
                    g.area.radius,
                    g.geology,
                    g.joint_azimuth_deg,
                    g.joint_spacing_m,
                    g.weathering,
                );
                self.rocks.geology = geology;
                self.rocks.strike = strike;
                self.rocks.joint = joint;
                self.rocks.weather = weather;
                (id, radius)
            }
            _ => return Ok(()),
        };
        self.rocks.path = Some(id);
        self.radius = radius;
        self.message = format!(
            "範囲 {} を選択    設定を変えて更新するか、別の場所に描けます",
            id
        );
        Ok(())
    }

    fn save_rocks(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        edits: impl IntoIterator<Item = RockEdit>,
    ) -> Result<()> {
        if self.comparison.is_some() || self.review_tab {
            return Err("比較を終了してから編集してください".into());
        }
        let ops: Vec<_> = edits
            .into_iter()
            .map(|edit| TerrainOperation::Rocks { edit })
            .collect();
        let prepared = self.review.prepare_edit(&ops)?;
        s.install_edit(renderer, prepared)?;
        self.committed();
        let count = self.review.cook().rocks().map_or(0, |r| r.instances.len());
        self.message = format!("岩 {count} 個    Ctrl + Z で取り消し    Ctrl + S で保存");
        Ok(())
    }
    fn replace_path(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        id: u64,
        area: BrushPath,
    ) -> Result<()> {
        let r = &self.rocks;
        let edit = match r.tool {
            Tool::Guide => {
                if area.points.len() < 2 {
                    return Err("岩を並べる線をドラッグして描いてください".into());
                }
                RockEdit::Guide {
                    guide: RockGuide {
                        id,
                        path: area,
                        kind: r.kind,
                        step_m: r.step,
                        span_m: r.span,
                    },
                }
            }
            Tool::Reserve => RockEdit::Reserve {
                reserve: RockReserve { id, area },
            },
            Tool::Strata => RockEdit::Strata {
                patch: BedrockPatch {
                    id,
                    area,
                    geology: r.geology,
                    joint_azimuth_deg: r.strike,
                    joint_spacing_m: r.joint,
                    weathering: r.weather,
                },
            },
            _ => return Err("誘導線か編集範囲を選んでください".into()),
        };
        self.save_rocks(s, renderer, [edit])?;
        self.rocks.path = Some(id);
        Ok(())
    }

    pub(super) fn rock_path(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        points: Vec<[f32; 2]>,
    ) -> Result<()> {
        use Tool::*;
        let xz = *points.last().ok_or("位置を指定してください")?;
        self.focus = xz;
        match self.rocks.tool {
            Move | Stamp => {
                let bed = self.review.surface();
                let y = bed.height(xz).ok_or("地形の範囲外です")?;
                let rock = if self.rocks.tool == Stamp {
                    let id = available(self.recipe().into_iter().flat_map(|r| {
                        r.pins
                            .iter()
                            .chain(&r.frozen)
                            .map(|p| p.id)
                            .chain(r.excluded.iter().copied())
                    }))?;
                    self.rocks.pin(id, xz, y)
                } else {
                    let mut p = self.picked().ok_or("移動する岩を選択してください")?;
                    let q = p.pose.center;
                    let lift = q.y() - bed.height([q.x(), q.z()]).ok_or("地形の範囲外です")?;
                    p.pose.center = Vec3::new(xz[0], y + lift, xz[1]);
                    p
                };
                self.save_rocks(s, renderer, [RockEdit::Pin { rock }])?;
                self.rocks.marked = Some(rock.id);
            }
            Select => {}
            tool => {
                let id = match tool {
                    Guide => available(self.guides().iter().map(|p| p.id))?,
                    Reserve => available(self.reserves().iter().map(|p| p.id))?,
                    _ => available(self.patches().iter().map(|p| p.id))?,
                };
                let area = BrushPath {
                    points,
                    radius: self.radius,
                    core: 0.58,
                    spline: true,
                };
                self.replace_path(s, renderer, id, area)?;
            }
        }
        Ok(())
    }

    fn adjust_rock(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        setting: Setting,
        dir: i8,
    ) -> Result<()> {
        use Setting::*;
        let d = f32::from(dir);
        let multiple = 1.12_f32.powi(i32::from(dir));
        let cycle = |i: u16| (i as i16 + i16::from(dir)).rem_euclid(PROTOTYPES as i16) as u16;
        let r = &mut self.rocks;
        match setting {
            Span => {
                let (a, b) = match r.kind {
                    RockKind::Wall => (2., 18.),
                    RockKind::Block => (0.6, 4.),
                    RockKind::Scree => (0.08, 0.4),
                };
                r.span = (r.span * multiple).clamp(a, b);
            }
            Step => r.step = (r.step * multiple).clamp(0.2, 64.),
            Strike => r.strike = (r.strike + 5. * d + 180.).rem_euclid(360.) - 180.,
            Joint => r.joint = (r.joint * multiple).clamp(0.05, 100.),
            Weather => r.weather = (r.weather + 0.05 * d).clamp(0., 1.),
            Model if r.tool == Tool::Stamp => r.model = cycle(r.model),
            _ => {
                let mut rock = self.picked().ok_or("岩を選択してください")?;
                let p = &mut rock.pose;
                match setting {
                    Yaw => {
                        p.yaw = (p.yaw + 5_f32.to_radians() * d).rem_euclid(std::f32::consts::TAU)
                    }
                    Tilt => p.tilt += 3_f32.to_radians() * d,
                    Size => p.size = p.size * multiple,
                    Height => p.center += Vec3::Y * (p.size.y() * 0.04).clamp(0.01, 0.25) * d,
                    Model => rock.prototype = cycle(rock.prototype),
                    _ => unreachable!(),
                }
                self.save_rocks(s, renderer, [RockEdit::Pin { rock }])?;
            }
        }
        Ok(())
    }

    pub(super) fn rock_command(
        &mut self,
        s: &mut Stage,
        renderer: &mut WindowRenderer,
        op: Command,
    ) -> Result<()> {
        if self.comparison.is_some() || self.review_tab {
            return Err("比較を終了してください".into());
        }
        self.mode = Mode::Edit;
        match op {
            Command::Tool(t) => {
                self.rocks.tool = t;
                self.rocks.path = None;
                self.message = self.rocks.hint().into();
            }
            Command::Kind(k) => self.rocks.set_kind(k),
            Command::Geology(g) => self.rocks.geology = g,
            Command::Set(setting, dir) => self.adjust_rock(s, renderer, setting, dir)?,
            Command::Browse(dir) => self.browse(dir)?,
            Command::Freeze => {
                let rock = self.picked().ok_or("固定する岩を選択してください")?;
                let edit = if self.pinned(rock.id) {
                    RockEdit::Unpin { id: rock.id }
                } else {
                    RockEdit::Freeze { rock }
                };
                self.save_rocks(s, renderer, [edit])?;
            }
            Command::Remove => {
                let id = self.picked().ok_or("取り除く岩を選択してください")?.id;
                let pinned = self.pinned(id);
                let unpin = pinned.then_some(RockEdit::Unpin { id });
                let exclude = (!pinned || id >> 63 == 1).then_some(RockEdit::Exclude { id });
                self.save_rocks(s, renderer, unpin.into_iter().chain(exclude))?;
                self.rocks.marked = None;
                self.rocks.tool = Tool::Select;
            }
            Command::Restore => {
                let id = *self
                    .recipe()
                    .and_then(|r| r.excluded.last())
                    .ok_or("除外中の岩はありません")?;
                self.save_rocks(s, renderer, [RockEdit::Restore { id }])?;
                self.rocks.marked = Some(id);
            }
            Command::ErasePath => {
                let id = self.rocks.path.ok_or("削除する範囲を選択してください")?;
                let edit = match self.rocks.tool {
                    Tool::Guide => RockEdit::RemoveGuide { id },
                    Tool::Reserve => RockEdit::RemoveReserve { id },
                    Tool::Strata => RockEdit::RemoveStrata { id },
                    _ => return Err("範囲を選択してください".into()),
                };
                self.save_rocks(s, renderer, [edit])?;
                self.rocks.path = None;
            }
            Command::UpdatePath => {
                let id = self.rocks.path.ok_or("更新する範囲を選択してください")?;
                let mut area = self.selected_path().ok_or("選択し直してください")?.clone();
                area.radius = self.radius;
                self.replace_path(s, renderer, id, area)?;
            }
            Command::Generate => {
                // Only toggle the editor's own rule. Project-defined rules keep their IDs.
                let id = u32::MAX;
                let edit = if let Some(old) = self
                    .recipe()
                    .and_then(|r| r.rules.iter().find(|p| p.id == id))
                {
                    if *old
                        != (RockRule {
                            id,
                            ..Default::default()
                        })
                    {
                        return Err("原本で同じ番号の規則が使われています".into());
                    }
                    RockEdit::RemoveRule { id }
                } else {
                    RockEdit::Rule {
                        rule: RockRule {
                            id,
                            ..Default::default()
                        },
                    }
                };
                self.save_rocks(s, renderer, [edit])?;
            }
        }
        Ok(())
    }
}
