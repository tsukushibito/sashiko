use super::super::rocks::{Command, Setting, Tool};
use super::*;
use sashiko::terrain::RockKind;
use sashiko_world_cook::terrain::Geology;

fn stone(command: Command) -> Action {
    Action::Stone(command)
}
fn row(n: usize) -> Rect {
    rect(36., 223. + n as f32 * 38., 222., 32.)
}

impl Panel {
    fn adjustment(&mut self, n: usize, label: &str, setting: Setting) -> Result<()> {
        let y = row(n).min[1];
        self.label(rect(36., y, 141., 32.), label, 14., LIGHT, false)?;
        for (dir, title, x) in [(-1, "−", 181.), (1, "＋", 222.)] {
            self.button(
                rect(x, y, 36., 32.),
                title,
                stone(Command::Set(setting, dir)),
                false,
            )?;
        }
        Ok(())
    }
    pub(super) fn stone_tools(&mut self, e: &Editor) -> Result<()> {
        let state = &e.rocks;
        let count = e.review.cook().rocks().map_or(0, |r| r.instances.len());
        self.label(rect(36., 103., 130., 30.), "岩と地質", 18., LIGHT, false)?;
        self.label(
            rect(169., 103., 89., 30.),
            &format!("{count} 個"),
            14.,
            GREEN,
            true,
        )?;
        let tool = |name, t| (name, stone(Command::Tool(t)), state.tool == t);
        self.group(
            rect(36., 143., 222., 32.),
            [
                tool("選択", Tool::Select),
                tool("手置き", Tool::Stamp),
                tool("移動", Tool::Move),
            ],
        )?;
        self.group(
            rect(36., 181., 222., 32.),
            [
                tool("誘導線", Tool::Guide),
                tool("除外域", Tool::Reserve),
                tool("地質", Tool::Strata),
            ],
        )?;
        match state.tool {
            Tool::Select | Tool::Move => {
                if let Some(rock) = e.picked() {
                    let pinned = e.pinned(rock.id);
                    let pose = rock.pose;
                    let kind = match rock.kind {
                        RockKind::Wall => "岩壁",
                        RockKind::Block => "大岩",
                        RockKind::Scree => "小石",
                    };
                    self.label(
                        row(0),
                        &format!(
                            "{}   /   {}",
                            kind,
                            if pinned {
                                "固定済み"
                            } else {
                                "自動配置"
                            }
                        ),
                        15.,
                        GOLD,
                        false,
                    )?;
                    self.label(row(1), &format!("ID   {}", rock.id), 13., MUTED, false)?;
                    self.adjustment(
                        2,
                        &format!("原型     {:02} / 12", rock.prototype + 1),
                        Setting::Model,
                    )?;
                    self.adjustment(
                        3,
                        &format!("向き     {:.0}°", pose.yaw.to_degrees()),
                        Setting::Yaw,
                    )?;
                    self.adjustment(
                        4,
                        &format!("傾き     {:.0}°", pose.tilt.to_degrees()),
                        Setting::Tilt,
                    )?;
                    self.adjustment(
                        5,
                        &format!("幅       {:.2} m", pose.size.x()),
                        Setting::Size,
                    )?;
                    self.adjustment(
                        6,
                        &format!("中心高  {:.2} m", pose.center.y()),
                        Setting::Height,
                    )?;
                    self.group(
                        row(7),
                        [
                            (
                                if pinned {
                                    "固定を解除"
                                } else {
                                    "その場で固定"
                                },
                                stone(Command::Freeze),
                                false,
                            ),
                            ("取り除く", stone(Command::Remove), false),
                        ],
                    )?;
                } else {
                    self.label(row(0), "未選択", 16., GOLD, false)?;
                    self.wrap(rect(36.,269.,222.,120.),"地形の岩をクリックして選択します。小石も選べます。固定した岩は誘導線を消しても残ります。",LIGHT,false)?;
                    self.wrap(
                        rect(36., 402., 222., 96.),
                        "最初の岩は手置き、または誘導線で配置します。",
                        MUTED,
                        false,
                    )?;
                }
                let excluded = e.recipe().map_or(0, |r| r.excluded.len());
                if excluded > 0 {
                    self.button(
                        row(8),
                        &format!("最後に除外した岩を戻す  ({excluded})"),
                        stone(Command::Restore),
                        false,
                    )?;
                }
            }
            Tool::Stamp | Tool::Guide => {
                let kind = |label, k| (label, stone(Command::Kind(k)), state.kind == k);
                self.group(
                    row(0),
                    [
                        kind("岩壁", RockKind::Wall),
                        kind("大岩", RockKind::Block),
                        kind("小石", RockKind::Scree),
                    ],
                )?;
                self.adjustment(1, &format!("幅     {:.2} m", state.span), Setting::Span)?;
                if state.tool == Tool::Stamp {
                    self.adjustment(
                        2,
                        &format!("原型     {:02} / 12", state.model + 1),
                        Setting::Model,
                    )?;
                    self.wrap(rect(36.,364.,222.,130.),"地面をクリックすると、固定した岩を置きます。向きや高さを変えるには「選択」に切り替えます。",LIGHT,false)?;
                } else {
                    self.adjustment(2, &format!("間隔  {:.2} m", state.step), Setting::Step)?;
                }
            }
            Tool::Reserve => {
                self.wrap(rect(36.,240.,222.,116.),"ドラッグした範囲から、自動で生成する岩と小石を取り除きます。手置きや固定済みの岩は保持します。",LIGHT,false)?;
            }
            Tool::Strata => {
                let rock = |label, k| (label, stone(Command::Geology(k)), state.geology == k);
                self.group(
                    row(0),
                    [
                        rock("花崗岩", Geology::Granite),
                        rock("砂岩", Geology::Sandstone),
                        rock("沖積土", Geology::Alluvium),
                    ],
                )?;
                self.adjustment(
                    1,
                    &format!("節理の向き  {:.0}°", state.strike),
                    Setting::Strike,
                )?;
                self.adjustment(2, &format!("節理幅  {:.2} m", state.joint), Setting::Joint)?;
                self.adjustment(
                    3,
                    &format!("風化     {:.0}%", state.weather * 100.),
                    Setting::Weather,
                )?;
            }
        }
        if matches!(state.tool, Tool::Guide | Tool::Strata | Tool::Reserve) {
            let (label, n) = match state.tool {
                Tool::Guide => ("誘導線", e.guides().len()),
                Tool::Strata => ("地質", e.patches().len()),
                _ => ("除外域", e.reserves().len()),
            };
            let y = row(4).min[1];
            self.label(
                rect(36., y, 141., 32.),
                &format!("半径     {:.2} m", e.radius),
                14.,
                LIGHT,
                false,
            )?;
            self.button(rect(181., y, 36., 32.), "−", Action::Radius(-1), false)?;
            self.button(rect(222., y, 36., 32.), "＋", Action::Radius(1), false)?;
            self.tag(
                36.,
                row(5).min[1] + 6.,
                &format!("保存した{label}    {n} 件"),
            )?;
            if n > 0 {
                let current = state.path.filter(|_| e.selected_path().is_some());
                let y = row(6).min[1];
                let status =
                    current.map_or_else(|| "範囲を選択".to_owned(), |id| format!("番号   {id}"));
                self.button(
                    rect(36., y, 36., 32.),
                    "‹",
                    stone(Command::Browse(-1)),
                    false,
                )?;
                self.label(rect(76., y, 142., 32.), &status, 14., GOLD, true)?;
                self.button(
                    rect(222., y, 36., 32.),
                    "›",
                    stone(Command::Browse(1)),
                    false,
                )?;
                if current.is_some() {
                    self.group(
                        row(7),
                        [
                            ("設定を反映", stone(Command::UpdatePath), false),
                            ("削除", stone(Command::ErasePath), false),
                        ],
                    )?;
                }
            }
            self.wrap(
                rect(36., row(8).min[1], 222., 62.),
                "ドラッグで追加します。変更する線や範囲は番号で選べます。",
                MUTED,
                false,
            )?;
        }
        let automatic = e
            .recipe()
            .is_some_and(|r| r.rules.iter().any(|rule| rule.id == u32::MAX));
        self.button(
            row(10),
            if automatic {
                "追加の自動配置を解除"
            } else {
                "地質から全域に自動配置"
            },
            stone(Command::Generate),
            automatic,
        )?;
        self.button(row(11), "地形ブラシに戻る   I", Action::Outcrops, false)
    }

    pub(super) fn stone_outline(&mut self, e: &Editor, lens: Lens, g: &TerrainDetail) {
        let accent = match e.rocks.tool {
            Tool::Reserve => 0xff9680,
            Tool::Strata => 0x9ed9ff,
            _ => GOLD,
        };
        if let Some(path) = e.selected_path() {
            let curve = path.polyline();
            let count = curve.len();
            let stride = count.div_ceil(96).max(1);
            let mut last = None;
            for (k, at) in curve.enumerate() {
                if k % stride != 0 && k + 1 != count {
                    continue;
                }
                let p = Self::project(lens, g, at).filter(|q| self.canvas(*q));
                if let (Some(from), Some(q)) = (last, p) {
                    self.line(from, q, 4., DARK);
                    self.line(from, q, 2., accent);
                }
                last = p;
            }
            let stride = path.points.len().div_ceil(32).max(1);
            for &at in path.points.iter().step_by(stride) {
                if let Some(q) = Self::project(lens, g, at).filter(|q| self.canvas(*q)) {
                    self.fill(rect(q[0] - 3., q[1] - 3., 6., 6.), accent, 3.);
                }
            }
            // Show the reach at both ends. Intermediate knots remain legible
            // even on long paths.
            for p in path.points.iter().step_by((path.points.len() - 1).max(1)) {
                let mut prev = None;
                for i in 0..=36 {
                    let (s, c) = (std::f32::consts::TAU * i as f32 / 36.).sin_cos();
                    let next =
                        Self::project(lens, g, [p[0] + path.radius * c, p[1] + path.radius * s])
                            .filter(|q| self.canvas(*q));
                    if let (Some(a), Some(b)) = (prev, next) {
                        self.line(a, b, 1.5, accent);
                    }
                    prev = next;
                }
            }
        }
        if matches!(e.rocks.tool, Tool::Select | Tool::Move | Tool::Stamp)
            && let Some(rock) = e.picked()
        {
            let [r, u, f] = lens.axes();
            let project = |v: Vec3| {
                let p = v - lens.eye;
                let z = p.dot(f);
                if z < 0.1 {
                    return None;
                }
                let k = 0.5 * SIZE[1] * camera::FOCAL / z;
                Some([0.5 * SIZE[0] + p.dot(r) * k, 0.5 * SIZE[1] - p.dot(u) * k])
            };
            let mut corners = [None; 8];
            for (i, q) in corners.iter_mut().enumerate() {
                let l = |bit| if i & bit == 0 { -0.5 } else { 0.5 };
                *q = project(rock.pose.point(Vec3::new(l(1), l(2), l(4))))
                    .filter(|v| self.canvas(*v));
            }
            for (i, p) in corners.iter().enumerate() {
                for mask in [1, 2, 4] {
                    if i & mask == 0
                        && let (Some(a), Some(b)) = (*p, corners[i | mask])
                    {
                        self.line(a, b, 3.5, DARK);
                        self.line(a, b, 1.5, accent);
                    }
                }
            }
            if let Some([x, y]) = project(rock.pose.center).filter(|q| self.canvas(*q)) {
                self.fill(rect(x - 5., y - 5., 10., 10.), DARK, 5.);
                self.fill(rect(x - 3., y - 3., 6., 6.), accent, 3.);
            }
        }
    }
}
