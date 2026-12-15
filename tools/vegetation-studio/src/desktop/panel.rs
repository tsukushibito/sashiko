//! Layout is rebuilt only when UI state changes. Hit testing uses the same
//! logical rectangles as painting, including after a DPI change.
use super::{
    Result,
    editor::{Action, Editor, Mode},
    fields::Field,
};
use sashiko_ui::{
    DisplayList, Draw, ImageId, Paint, Rect,
    text::{TextEngine, TextLayout},
};
use sashiko_vegetation::{Habitat, PRESETS, Simulation};

pub const LIMIT: usize = 2048;
pub const WIDTH: f32 = 326.;
pub const MIN: [f32; 2] = [1160., 776.];
const DARK: u32 = 0x142522;
const PANEL: u32 = 0x1b302c;
const BUTTON: u32 = 0x2a423d;
const LIGHT: u32 = 0xf5f6ed;
const MUTED: u32 = 0xb0c6be;
const GREEN: u32 = 0xbce593;
const GOLD: u32 = 0xfacf78;

pub(super) fn rgba(rgb: u32) -> [f32; 4] {
    let channel = |shift: u32| {
        let s = ((rgb >> shift) & 255) as f32 / 255.;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    [channel(16), channel(8), channel(0), 1.]
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::xywh(x, y, w, h)
}

pub struct Panel {
    text: TextEngine,
    pub layouts: Vec<TextLayout>,
    pub list: DisplayList,
    draws: Vec<Draw>,
    hit: Vec<(Rect, Action)>,
    hover: Option<Action>,
    pub size: [f32; 2],
}

impl Panel {
    pub fn new() -> Result<Self> {
        let font = super::repo().join("examples/renderer-scenes/assets/gui/NotoSansJP-Regular.otf");
        let text =
            TextEngine::new("ja-JP", [std::fs::read(font)?]).map_err(|e| format!("{e:?}"))?;
        Ok(Self {
            text,
            layouts: Vec::new(),
            list: DisplayList::with_capacity(LIMIT),
            draws: Vec::with_capacity(LIMIT),
            hit: Vec::new(),
            hover: None,
            size: MIN,
        })
    }
    pub fn target(&self, p: [f32; 2]) -> Option<(Rect, Action)> {
        self.hit.iter().rev().find(|(r, _)| r.contains(p)).copied()
    }
    fn paint(&mut self, bounds: Rect, paint: Paint) {
        self.draws.push(Draw {
            bounds,
            clip: None,
            paint,
        });
    }
    fn fill(&mut self, r: Rect, color: u32, radius: f32) {
        self.paint(
            r,
            Paint::Rounded {
                color: rgba(color),
                radius,
                stroke: 0.,
            },
        );
    }
    fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: u32) {
        let r = Rect {
            min: std::array::from_fn(|i| from[i].min(to[i])),
            max: std::array::from_fn(|i| from[i].max(to[i])),
        };
        self.paint(
            r.inset(-width),
            Paint::Line {
                from,
                to,
                width,
                color: rgba(color),
            },
        );
    }
    fn label(&mut self, r: Rect, txt: &str, px: f32, color: u32, center: bool) -> Result<()> {
        let layout = self
            .text
            .prepare(txt, "Noto Sans JP", px, px * 1.4, None)
            .or_else(|_| self.text.prepare("...", "Noto Sans JP", px, px * 1.4, None))
            .map_err(|e| format!("{e:?}"))?;
        let [w, h] = layout.size();
        let x = if center {
            r.center()[0] - w * 0.5
        } else {
            r.min[0]
        };
        self.draws.extend(layout.colored(
            [x.round(), (r.center()[1] - h * 0.5).round()],
            Some(r),
            rgba(color),
        ));
        self.layouts.push(layout);
        Ok(())
    }
    fn button(&mut self, r: Rect, title: &str, a: Action, on: bool) -> Result<()> {
        self.hit.push((r, a));
        let hovered = self.hover == Some(a);
        let color = match (on, hovered) {
            (true, true) => 0xdaf7b9,
            (true, _) => GREEN,
            (_, true) => 0x44645a,
            _ => BUTTON,
        };
        self.fill(r, color, 6.);
        self.label(r, title, 14., if on { DARK } else { LIGHT }, true)
    }
    fn number(&mut self, e: &Editor, r: Rect, f: Option<Field>) -> Result<()> {
        let active = e.entry.as_ref().filter(|(key, _)| *key == f);
        let value = if let Some((_, v)) = active {
            format!("{v}|")
        } else if let Some(f) = f {
            format!("{:.*}", f.range().precision, f.read(&e.studio.document))
        } else {
            e.studio.document.growth.seed.to_string()
        };
        self.hit.push((r, Action::Edit(f)));
        self.fill(
            r,
            if active.is_some() {
                GREEN
            } else if self.hover == Some(Action::Edit(f)) {
                BUTTON
            } else {
                DARK
            },
            4.,
        );
        self.label(
            r,
            &value,
            13.,
            if active.is_some() { DARK } else { LIGHT },
            true,
        )
    }
    fn curve(&mut self, e: &Editor, y: f32, field: fn(usize) -> Field) -> Result<()> {
        let range = field(0).range();
        self.label(rect(20., y, 180., 23.), range.label, 15., LIGHT, false)?;
        self.label(
            rect(193., y, 121., 23.),
            &format!("0 ～ {} 年", e.studio.document.species.maturity),
            13.,
            MUTED,
            true,
        )?;
        let r = rect(41., y + 37., 244., 104.);
        self.fill(r.inset(-7.), DARK, 7.);
        for i in 0..5 {
            let x = r.min[0] + 61. * i as f32;
            self.line([x, r.min[1]], [x, r.max[1]], 1., BUTTON);
            let h = r.min[1] + 26. * i as f32;
            self.line([r.min[0], h], [r.max[0], h], 1., BUTTON);
        }
        let mut last = None;
        for i in 0..5 {
            let f = field(i);
            let x = r.min[0] + i as f32 * 61.;
            let y = r.max[1] - r.size()[1] * range.ratio(f.read(&e.studio.document));
            if let Some(prev) = last {
                self.line(prev, [x, y], 2.2, GREEN);
            }
            let a = Action::Curve(f);
            self.hit
                .push((rect(x - 23., r.min[1], 46., r.size()[1]), a));
            self.fill(
                rect(x - 5., y - 5., 10., 10.),
                if self.hover == Some(a) { GOLD } else { GREEN },
                5.,
            );
            self.number(e, rect(x - 24., r.max[1] + 14., 48., 25.), Some(f))?;
            last = Some([x, y]);
        }
        Ok(())
    }
    fn inspector(&mut self, e: &Editor) -> Result<()> {
        use Action::*;
        let h = self.size[1];
        let d = &e.studio.document;
        self.fill(rect(0., 60., WIDTH, h - 60.), PANEL, 0.);
        self.label(
            rect(20., 76., 130., 24.),
            "樹種プリセット",
            14.,
            MUTED,
            false,
        )?;
        self.label(
            rect(174., 76., 132., 24.),
            &d.species.name,
            14.,
            GREEN,
            true,
        )?;
        for (i, name) in ["スギ", "ケヤキ", "アカマツ"].iter().enumerate() {
            self.button(
                rect(20. + 97. * i as f32, 106., 92., 34.),
                name,
                Species(i),
                d.species.material == PRESETS[i].0,
            )?;
        }
        self.label(rect(20., 152., 57., 30.), "シード", 14., MUTED, false)?;
        self.number(e, rect(80., 152., 168., 30.), None)?;
        self.button(rect(255., 152., 51., 30.), "+ 1", Next, false)?;
        self.label(rect(20., 196., 200., 24.), "生育環境", 14., MUTED, false)?;
        for (i, (key, name)) in Habitat::ALL
            .into_iter()
            .zip(["開放地", "林縁", "林内"])
            .enumerate()
        {
            self.button(
                rect(20. + 97. * i as f32, 226., 92., 32.),
                name,
                Site(key),
                d.environment.habitat == key,
            )?;
        }
        self.fill(rect(0., 277., WIDTH, 43.), DARK, 0.);
        for (i, (key, name)) in [
            super::fields::Tab::Form,
            super::fields::Tab::Foliage,
            super::fields::Tab::Site,
            super::fields::Tab::Curves,
        ]
        .into_iter()
        .zip(["樹形", "枝葉", "環境", "曲線"])
        .enumerate()
        {
            let r = rect(7. + 78. * i as f32, 277., 78., 42.);
            self.hit.push((r, Tab(key)));
            let on = e.tab == key;
            if on {
                self.fill(rect(r.min[0] + 12., 317., 54., 3.), GREEN, 1.5);
            }
            self.label(r, name, 15., if on { GREEN } else { MUTED }, true)?;
        }
        let row = ((h - 365.) / 8.).min(65.);
        for (i, &f) in e.tab.fields().iter().enumerate() {
            let y = 332. + row * i as f32;
            let range = f.range();
            self.label(rect(20., y, 190., 23.), range.label, 14., LIGHT, false)?;
            self.number(e, rect(231., y, 75., 23.), Some(f))?;
            let x = 24. + 277. * range.ratio(f.read(d));
            self.line([24., y + 34.], [301., y + 34.], 3., 0x4b645b);
            if x > 24. {
                self.line([24., y + 34.], [x, y + 34.], 3., GREEN);
            }
            self.hit.push((rect(24., y + 24., 277., 20.), Slide(f)));
            self.fill(
                rect(x - 5., y + 29., 10., 10.),
                if self.hover == Some(Slide(f)) {
                    GOLD
                } else {
                    GREEN
                },
                5.,
            );
        }
        if e.tab == super::fields::Tab::Curves {
            self.curve(e, 342., Field::Extension)?;
            self.curve(e, 547., Field::Control)?;
        }
        if e.tab == super::fields::Tab::Site {
            let y = 344. + row * 5.;
            self.label(
                rect(20., y, 280., 26.),
                "シミュレーション",
                14.,
                MUTED,
                false,
            )?;
            for (i, (key, label)) in [
                (Simulation::Architecture, "樹形規則"),
                (Simulation::Space, "＋空間"),
                (Simulation::Light, "＋日照"),
                (Simulation::Full, "＋荷重"),
            ]
            .into_iter()
            .enumerate()
            {
                self.button(
                    rect(
                        20. + (i % 2) as f32 * 146.,
                        y + 31. + (i / 2) as f32 * 37.,
                        140.,
                        31.,
                    ),
                    label,
                    Model(key),
                    d.growth.simulation == key,
                )?;
            }
            self.label(
                rect(20., y + 111., 285., 24.),
                &format!(
                    "障害物  {} 個   /   JSON で指定",
                    d.environment.obstacles.len()
                ),
                13.,
                MUTED,
                false,
            )?;
        }
        self.label(
            rect(20., h - 34., 296., 22.),
            if e.entry.is_some() {
                "Enter  確定       Esc  キャンセル"
            } else {
                "数値をクリックして直接入力"
            },
            13.,
            MUTED,
            false,
        )
    }
}

impl Panel {
    fn toolbar(&mut self, e: &Editor) -> Result<()> {
        let [w, h] = self.size;
        self.fill(rect(0., 0., w, 60.), DARK, 0.);
        for (from, to) in [
            ([34., 47.], [34., 12.]),
            ([34., 37.], [19., 23.]),
            ([34., 31.], [48., 17.]),
            ([34., 24.], [26., 16.]),
            ([34., 43.], [48., 29.]),
        ] {
            self.line(from, to, 2.4, GREEN);
        }
        self.label(rect(66., 4., 235., 30.), "樹形スタジオ", 19., LIGHT, false)?;
        self.label(
            rect(67., 31., 242., 20.),
            "S A S H I K O    /    V E G E T A T I O N",
            11.,
            GREEN,
            false,
        )?;
        for (i, (a, name)) in [
            (Action::Undo, "元に戻す"),
            (Action::Redo, "やり直す"),
            (Action::Pin, "A に記録"),
            (
                Action::Compare,
                if e.comparing {
                    "B に戻る"
                } else {
                    "A を表示"
                },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                rect(
                    WIDTH + 16. + i as f32 * 92. + (i / 2) as f32 * 13.,
                    13.,
                    85.,
                    34.,
                ),
                name,
                a,
                a == Action::Compare && e.comparing,
            )?;
        }
        self.button(rect(w - 349., 13., 92., 34.), "読込", Action::Load, false)?;
        self.button(rect(w - 250., 13., 92., 34.), "保存", Action::Save, false)?;
        self.button(
            rect(w - 151., 13., 134., 34.),
            "glTF 書き出し",
            Action::Export,
            true,
        )?;
        self.fill(rect(WIDTH + 18., 79., 299., 42.), DARK, 9.);
        for (i, (mode, name)) in [Mode::Tree, Mode::Bare, Mode::Skeleton, Mode::Exposure]
            .into_iter()
            .zip(["全体", "枝幹", "骨格", "受光量"])
            .enumerate()
        {
            self.button(
                rect(WIDTH + 23. + 73. * i as f32, 84., 69., 32.),
                name,
                Action::Mode(mode),
                e.mode == mode,
            )?;
        }
        self.fill(rect(w - 334., 79., 316., 42.), DARK, 9.);
        for i in 0..3 {
            self.button(
                rect(w - 329. + 72. * i as f32, 84., 68., 32.),
                &format!("LOD {i}"),
                Action::Lod(i),
                e.lod == i,
            )?;
        }
        self.button(
            rect(w - 111., 84., 88., 32.),
            "全景  F",
            Action::Reset,
            false,
        )?;
        if e.mode == Mode::Exposure {
            self.fill(rect(WIDTH + 18., 131., 289., 31.), PANEL, 6.);
            for (i, (v, c)) in super::geometry::EXPOSURE.into_iter().enumerate() {
                self.fill(rect(WIDTH + 30. + 69. * i as f32, 142., 10., 10.), c, 5.);
                self.label(
                    rect(WIDTH + 46. + 69. * i as f32, 133., 48., 27.),
                    v,
                    12.,
                    LIGHT,
                    false,
                )?;
            }
        }
        let shown = e.shown();
        let stats = &shown.asset.lods[e.lod];
        let n = match e.mode {
            Mode::Tree => (stats.wood.indices.len() + stats.foliage.indices.len()) / 3,
            Mode::Bare => stats.wood.indices.len() / 3,
            _ => shown.tree.segments().len() * 8,
        };
        self.fill(rect(WIDTH, h - 76., w - WIDTH, 76.), DARK, 0.);
        let x = WIDTH + 19.;
        self.fill(
            rect(x, h - 56., 34., 34.),
            if e.comparing { GOLD } else { GREEN },
            6.,
        );
        self.label(
            rect(x, h - 56., 34., 34.),
            if e.comparing { "A" } else { "B" },
            18.,
            DARK,
            true,
        )?;
        let d = &shown.design;
        self.label(
            rect(x + 49., h - 66., 238., 26.),
            &format!(
                "{}    {} 年    {:.2} m",
                d.species.name, d.growth.age, shown.asset.height
            ),
            16.,
            LIGHT,
            false,
        )?;
        self.label(
            rect(x + 49., h - 39., 256., 27.),
            &format!("{} 節    /    {} 三角形", shown.tree.segments().len(), n),
            13.,
            MUTED,
            false,
        )?;
        let status = if e.studio.busy {
            "生成中…"
        } else if e.status.is_empty() {
            "左ドラッグ  回転     右ドラッグ  移動     ホイール  拡大・縮小"
        } else {
            &e.status
        };
        self.label(
            rect(x + 292., h - 66., w - x - 306., 26.),
            status,
            14.,
            if status.starts_with('!') { GOLD } else { LIGHT },
            false,
        )?;
        self.label(
            rect(x + 292., h - 38., w - x - 306., 26.),
            "Space  A / B 切替      N  次のシード      JSON をドロップして読込",
            13.,
            MUTED,
            false,
        )
    }

    pub fn prepare(&mut self, e: &Editor, size: [f32; 2]) -> Result<()> {
        self.size = size;
        self.hover = e.hover;
        self.draws.clear();
        self.layouts.clear();
        self.hit.clear();
        let [w, h] = size;
        self.paint(rect(0., 0., w, h), Paint::Image(ImageId::Asset(0)));
        self.hit
            .push((rect(WIDTH, 60., w - WIDTH, h - 136.), Action::Canvas));
        self.inspector(e)?;
        self.toolbar(e)?;
        self.list
            .replace(&self.draws)
            .map_err(|e| format!("UI capacity {}", e.required))?;
        self.text.retain_in_use();
        Ok(())
    }
}
