//! Stable hit rectangles share the same logical coordinates as painting.
//! Camera motion only updates the terrain outline, not the text layouts.
use super::*;
#[path = "panel/outcrops.rs"]
mod outcrops;
use sashiko_renderer_pbr::core::runtime::ManagedImage;
use sashiko_ui::{
    DisplayList, Draw, ImageId, Paint, Rect,
    text::{TextEngine, TextLayout},
};
use sashiko_ui_renderer::{
    ResolvedImage,
    atlas::GlyphAtlas,
    surface::{Surface, SurfaceRenderer},
};

pub(in super::super) const LIMIT: usize = 2048;
pub(in super::super) const PAGE: u32 = 1024;
const DARK: u32 = 0x112221;
const PANEL: u32 = 0x192d2d;
const BUTTON: u32 = 0x2c4240;
const LIGHT: u32 = 0xf0f8f5;
const MUTED: u32 = 0xadc3c0;
const GREEN: u32 = 0x99e8c2;
const GOLD: u32 = 0xffcc86;
const LEFT: Rect = Rect {
    min: [18., 90.],
    max: [276., 728.],
};
const RIGHT: Rect = Rect {
    min: [1102., 90.],
    max: [1422., 708.],
};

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

pub(in super::super) struct Panel {
    text: TextEngine,
    layouts: Vec<TextLayout>,
    labels: Vec<(String, f32, Option<f32>)>,
    used: usize,
    list: DisplayList,
    draws: Vec<Draw>,
    base: usize,
    hit: Vec<(Rect, Action)>,
    hover: Option<Action>,
    visible: bool,
    glyphs: Option<(GlyphAtlas, ManagedImage)>,
    surface: SurfaceRenderer,
}
impl Panel {
    pub(in super::super) fn new() -> Result<Self> {
        let font = include_bytes!("../../../../crates/sashiko-ui/fonts/NotoSansJP-Regular.otf");
        let text = TextEngine::new("ja-JP", [font.to_vec()]).map_err(|e| format!("{e:?}"))?;
        Ok(Self {
            text,
            layouts: Vec::new(),
            labels: Vec::new(),
            used: 0,
            list: DisplayList::with_capacity(LIMIT),
            draws: Vec::with_capacity(LIMIT),
            hit: Vec::new(),
            hover: None,
            visible: false,
            glyphs: None,
            base: 0,
            surface: SurfaceRenderer::new(LIMIT),
        })
    }
    pub(super) fn target(&self, pos: [f32; 2]) -> Option<Action> {
        self.hit
            .iter()
            .rev()
            .find(|(r, _)| r.contains(pos))
            .map(|(_, a)| *a)
    }
    #[allow(
        dead_code,
        reason = "Only the verification host drives controls by name"
    )]
    pub(super) fn center(&self, action: Action) -> Result<[f32; 2]> {
        self.hit
            .iter()
            .find(|(_, a)| *a == action)
            .map(|(r, _)| r.center())
            .ok_or_else(|| "missing editor control".into())
    }
    pub(super) fn hover(&mut self, pos: [f32; 2]) -> bool {
        let target = self.target(pos);
        let changed = target != self.hover;
        self.hover = target;
        changed
    }
    pub(super) fn canvas(&self, pos: [f32; 2]) -> bool {
        self.visible && pos[1] > 72. && pos[1] < 746. && !LEFT.contains(pos) && !RIGHT.contains(pos)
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
    // Keep just the current panel's text. Hover, messages and changing
    // brush values otherwise shape all Japanese labels on every update.
    fn shape(&mut self, txt: &str, px: f32, wrap: Option<f32>) -> Result<usize> {
        let i = self.used;
        self.used += 1;
        if self
            .labels
            .get(i)
            .is_some_and(|(s, size, w)| s == txt && *size == px && *w == wrap)
        {
            return Ok(i);
        }
        let line = if wrap.is_some() { 22. } else { px * 1.4 };
        let layout = self
            .text
            .prepare(txt, "Noto Sans JP", px, line, wrap)
            .or_else(|err| {
                if wrap.is_none() {
                    self.text.prepare("...", "Noto Sans JP", px, line, None)
                } else {
                    Err(err)
                }
            })
            .map_err(|e| format!("{e:?}"))?;
        if i == self.layouts.len() {
            self.labels.push((txt.to_owned(), px, wrap));
            self.layouts.push(layout);
        } else {
            let (s, size, w) = &mut self.labels[i];
            s.clear();
            s.push_str(txt);
            *size = px;
            *w = wrap;
            self.layouts[i] = layout;
        }
        Ok(i)
    }
    fn label(&mut self, r: Rect, txt: &str, px: f32, color: u32, center: bool) -> Result<()> {
        let i = self.shape(txt, px, None)?;
        let layout = &self.layouts[i];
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
        Ok(())
    }
    fn button(&mut self, r: Rect, title: &str, a: Action, on: bool) -> Result<()> {
        self.hit.push((r, a));
        let hovered = self.hover == Some(a);
        let color = match (on, hovered) {
            (true, true) => 0xc3f9d8,
            (true, _) => GREEN,
            (_, true) => 0x47615e,
            _ => BUTTON,
        };
        self.fill(r, color, 6.);
        self.label(r, title, 14., if on { DARK } else { LIGHT }, true)
    }

    fn tag(&mut self, x: f32, y: f32, title: &str) -> Result<()> {
        self.label(rect(x, y, 270., 24.), title, 14., MUTED, false)
    }
    fn group<const N: usize>(&mut self, r: Rect, items: [(&str, Action, bool); N]) -> Result<()> {
        let w = (r.max[0] - r.min[0] + 6.) / N as f32;
        for (i, (title, a, on)) in items.into_iter().enumerate() {
            self.button(
                rect(
                    r.min[0] + i as f32 * w,
                    r.min[1],
                    w - 6.,
                    r.max[1] - r.min[1],
                ),
                title,
                a,
                on,
            )?;
        }
        Ok(())
    }
    fn wrap(&mut self, r: Rect, value: &str, color: u32, tail: bool) -> Result<()> {
        let i = self.shape(value, 15., Some(r.max[0] - r.min[0]))?;
        let layout = &self.layouts[i];
        let y = if tail {
            (r.max[1] - layout.size()[1]).min(r.min[1])
        } else {
            r.min[1]
        };
        self.draws
            .extend(layout.colored([r.min[0], y], Some(r), rgba(color)));
        Ok(())
    }
    fn layout(&mut self, e: &Editor, sound: &ambience::Sound) -> Result<()> {
        self.used = 0;
        self.draws.clear();
        self.hit.clear();
        self.visible = !e.hidden;
        self.paint(
            rect(0., 0., SIZE[0], SIZE[1]),
            Paint::Image(ImageId::Asset(0)),
        );
        if self.visible {
            self.fill(rect(0., 0., 1440., 70.), DARK, 0.);
            // A small three-ridge mark, drawn with the same primitives as
            // the projected brush and stroke.
            for j in 0..3 {
                let x = 24. + j as f32 * 8.;
                self.line([x, 44.], [x + 10., 24.], 2.6, GREEN);
            }
            self.line([50., 24.], [61., 44.], 2.6, GREEN);
            self.label(
                rect(76., 12., 168., 42.),
                "Terrain Editor",
                19.,
                LIGHT,
                false,
            )?;
            self.group(
                rect(216., 16., 312., 38.),
                [
                    ("編集  B", Action::Mode(Mode::Edit), e.mode == Mode::Edit),
                    ("飛行  F", Action::Mode(Mode::Fly), e.mode == Mode::Fly),
                    ("歩行  G", Action::Mode(Mode::Walk), e.mode == Mode::Walk),
                    ("40 cm  H", Action::Mode(Mode::Close), e.mode == Mode::Close),
                ],
            )?;
            self.group(
                rect(542., 16., 368., 38.),
                std::array::from_fn::<_, 6, _>(|i| (CAMERA_NAMES[i], Action::Camera(i), false)),
            )?;
            self.group(
                rect(944., 16., 380., 38.),
                [
                    ("元に戻す", Action::History(false), false),
                    ("やり直す", Action::History(true), false),
                    ("再読込", Action::Reload, false),
                    ("保存", Action::Publish, true),
                ],
            )?;
            self.button(rect(1338., 16., 84., 38.), "隠す  Tab", Action::Hide, false)?;
            self.fill(LEFT, PANEL, 12.);
            self.fill(RIGHT, PANEL, 12.);
            if e.rocks.active {
                self.stone_tools(e)?;
            } else if e.planting.is_some() {
                self.plant_tools(e)?;
            } else if e.layers {
                self.layer_list(e)?;
            } else {
                self.tools(e)?;
            }
            let state = match e.published {
                _ if e.regeneration.is_some() => "再生成中",
                Some((d, Some(_))) if d == e.review.data().base => "地形・水・天候 保存済",
                Some((d, None)) if d == e.review.data().base => "地形 保存済  水 未保存",
                _ => "地形・水 未確認",
            };
            self.tag(36., 691., &format!("自動保存 / {state}"))?;
            self.group(
                rect(1120., 108., 284., 38.),
                [
                    (
                        "環境",
                        Action::Review(false),
                        !e.review_tab && !e.layers && e.planting.is_none() && !e.rocks.active,
                    ),
                    ("岩", Action::Outcrops, e.rocks.active),
                    ("植生", Action::Plants, e.planting.is_some()),
                    ("管理", Action::Layers, e.layers),
                    ("Codex", Action::Review(true), e.review_tab),
                ],
            )?;
            if e.review_tab {
                self.inbox(e)?;
            } else {
                self.climate(e, sound)?;
            }
            self.fill(rect(0., 750., 1440., 60.), DARK, 0.);
            let hint = match e.mode {
                Mode::Edit if e.rocks.active => e.rocks.hint(),
                Mode::Edit if e.layers => "調査で地点を選択    保護・土壌で描く",
                Mode::Edit if e.review_tab => "左クリック  範囲指定    C  環境に戻る",
                Mode::Edit => "左ドラッグ  描く    ホイール  半径    C  Codex",
                Mode::Walk => "WASD  歩く    Shift  走る    H  地上 40 cm",
                Mode::Close => "WASD  低速移動    G  歩行    7〜0  地表の視点",
                Mode::Fly => "WASD  移動    Q / E  高さ    Shift  高速",
            };
            self.fill(
                rect(26., 776., 8., 8.),
                if e.after { GOLD } else { GREEN },
                4.,
            );
            let msg = e.message.chars().take(110).collect::<String>();
            self.label(rect(48., 762., 810., 34.), &msg, 15., LIGHT, false)?;
            self.label(rect(880., 762., 528., 34.), hint, 14., MUTED, true)?;
        }
        self.text.retain_in_use();
        self.layouts.truncate(self.used);
        self.labels.truncate(self.used);
        self.base = self.draws.len();
        Ok(())
    }
    fn tools(&mut self, e: &Editor) -> Result<()> {
        let doc = e.review.cook().document();
        let grass = e.brush == Brush::Grass && !e.review_tab;
        if grass {
            self.button(
                rect(36., 103., 222., 32.),
                "‹  地形ブラシ",
                Action::Tool(Brush::Raise),
                false,
            )?;
        } else {
            self.label(rect(36., 106., 220., 32.), "地形ブラシ", 18., LIGHT, false)?;
        }
        if e.review_tab {
            self.tag(36., 153., "依頼の範囲")?;
            self.wrap(
                rect(36., 188., 222., 72.),
                "地表をクリックして中心を選び、ホイールで半径を調整します。",
                LIGHT,
                false,
            )?;
            self.label(
                rect(36., 270., 224., 36.),
                &format!("X  {:.1} m      Z  {:.1} m", e.focus[0], e.focus[1]),
                16.,
                GOLD,
                false,
            )?;
            self.button(
                rect(36., 316., 222., 36.),
                "直接編集に戻る",
                Action::Review(false),
                false,
            )?;
        } else if grass {
            for (k, name) in e
                .review
                .cook()
                .document()
                .palette
                .iter()
                .map(|m| m.name.as_str())
                .chain(["自動に戻す"])
                .enumerate()
            {
                let y = 143. + k as f32 * 36.;
                self.button(
                    rect(36., y, 222., 32.),
                    name,
                    Action::Style(k),
                    e.style == k,
                )?;
                if k < 5 {
                    self.paint(
                        rect(42., y + 3., 43., 26.),
                        Paint::Image(ImageId::Asset(k as u64 + 1)),
                    );
                    self.label(
                        rect(200., y, 53., 32.),
                        &format!("{}%", e.mixture[k]),
                        13.,
                        if e.style == k { DARK } else { MUTED },
                        true,
                    )?;
                }
            }
            for (j, (name, v, minus, plus)) in [
                (
                    "強度",
                    e.strength,
                    Action::Strength(-1),
                    Action::Strength(1),
                ),
                ("ぼかし", e.feather, Action::Feather(-1), Action::Feather(1)),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 36. + j as f32 * 114.;
                self.label(
                    rect(x, 399., 108., 24.),
                    &format!("{name} {:.0}%", 100. * v),
                    13.,
                    MUTED,
                    true,
                )?;
                self.group(
                    rect(x, 424., 108., 29.),
                    [("−", minus, false), ("＋", plus, false)],
                )?;
            }
        } else {
            for (j, pair) in Brush::ALL.as_chunks::<2>().0.iter().enumerate() {
                self.group(
                    rect(36., 148. + 42. * j as f32, 222., 36.),
                    pair.map(|b| (b.name(), Action::Tool(b), e.brush == b)),
                )?;
            }
        }
        for (j, (name, v, dec, inc)) in [
            ("半径", e.radius, Action::Radius(-1), Action::Radius(1)),
            ("高さ", e.power, Action::Power(-1), Action::Power(1)),
        ]
        .into_iter()
        .enumerate()
        {
            if j != 0
                && (e.review_tab || !matches!(e.brush, Brush::Raise | Brush::Lower | Brush::River))
            {
                continue;
            }
            let y = 370. + 42. * j as f32;
            self.label(
                rect(36., y, 128., 34.),
                &format!("{name}   {v:.1} m"),
                15.,
                LIGHT,
                false,
            )?;
            self.group(
                rect(172., y, 86., 34.),
                [("−", dec, false), ("＋", inc, false)],
            )?;
        }
        self.line([36., 460.], [258., 460.], 1., BUTTON);
        self.tag(36., 470., "編集レイヤー")?;
        if let Some(layer) = doc.layers.iter().find(|l| l.id == e.layer) {
            self.button(rect(36., 502., 36., 34.), "‹", Action::Layer(-1), false)?;
            self.label(
                rect(78., 502., 138., 34.),
                &layer.name.chars().take(14).collect::<String>(),
                15.,
                LIGHT,
                true,
            )?;
            self.button(rect(222., 502., 36., 34.), "›", Action::Layer(1), false)?;
            if !e.review_tab {
                self.group(
                    rect(36., 544., 222., 34.),
                    [
                        ("表示", Action::Enable, layer.enabled),
                        ("固定", Action::Lock, layer.locked),
                        ("追加", Action::Add, false),
                    ],
                )?;
            }
        } else if !e.review_tab {
            self.button(rect(36., 502., 222., 34.), "追加", Action::Add, false)?;
        }
        self.line([36., 594.], [258., 594.], 1., BUTTON);
        self.tag(
            36.,
            604.,
            &format!(
                "{:.0} m    /    版 {}",
                doc.recipe.grid.spacing() * (doc.recipe.grid.dimensions()[0] - 1) as f32,
                e.review.data().revision
            ),
        )?;
        if !e.review_tab {
            self.group(
                rect(36., 642., 222., 40.),
                [
                    ("再生成", Action::Seed, false),
                    ("侵食", Action::Erode, doc.recipe.erosion.steps > 0),
                ],
            )?;
        } else {
            self.label(
                rect(36., 640., 224., 44.),
                if e.after {
                    "提案をプレビュー中"
                } else {
                    "現在の原本を表示中"
                },
                15.,
                if e.after { GOLD } else { GREEN },
                false,
            )?;
        }
        Ok(())
    }
    fn climate(&mut self, e: &Editor, sound: &ambience::Sound) -> Result<()> {
        let row = |y| rect(1120., y, 284., 36.);
        self.tag(1120., 168., "時刻    T")?;
        self.group(
            row(198.),
            HOUR_ORDER.map(|i| (HOURS[i].1, Action::Sun(i), e.hour == i)),
        )?;
        self.tag(1120., 249., "雨量 mm/h    R")?;
        self.group(
            row(279.),
            RAIN_ORDER.map(|i| {
                (
                    ["晴れ", "8", "90", "乾燥", "2", "24", "50"][i],
                    Action::Rain(i),
                    e.rain == i,
                )
            }),
        )?;
        self.tag(1120., 330., "風速    V")?;
        self.group(
            row(360.),
            std::array::from_fn::<_, 3, _>(|i| {
                (["無風", "3 m/s", "9 m/s"][i], Action::Wind(i), e.wind == i)
            }),
        )?;
        self.tag(1120., 411., "間接光    L")?;
        self.group(
            row(441.),
            [
                ("通常", Action::Light(Light::Ibl), e.light == Light::Ibl),
                (
                    "DDGI",
                    Action::Light(Light::Dynamic),
                    e.light == Light::Dynamic,
                ),
                (
                    "DDGI 固定",
                    Action::Light(Light::Fixed),
                    e.light == Light::Fixed,
                ),
            ],
        )?;
        self.tag(
            1120.,
            492.,
            if sound.live() {
                "環境音"
            } else {
                "環境音    オフライン"
            },
        )?;
        self.group(
            row(522.),
            [
                ("雨音", Action::Sound(0), sound.enabled[0]),
                ("風音", Action::Sound(1), sound.enabled[1]),
                ("草擦れ", Action::Sound(2), sound.grass_enabled),
            ],
        )?;
        self.line([1120., 582.], [1404., 582.], 1., BUTTON);
        self.tag(1120., 600., "水の時間    1 ステップ 30 秒")?;
        self.group(
            row(641.),
            [
                (
                    if e.paused { "再生" } else { "一時停止" },
                    Action::Pause,
                    e.paused,
                ),
                ("1 ステップ", Action::Step, false),
                ("初期化", Action::Reset, false),
            ],
        )?;
        Ok(())
    }
    fn inbox(&mut self, e: &Editor) -> Result<()> {
        self.tag(1120., 164., "ローカル依頼    /    Ctrl + V で貼付")?;
        self.hit
            .push((rect(1120., 195., 284., 78.), Action::StartText));
        self.fill(
            rect(1120., 195., 284., 78.),
            if e.typing { BUTTON } else { DARK },
            6.,
        );
        let mut text = format!("{}{}", e.text, e.composition);
        if e.typing {
            text.push('│');
        } else if text.is_empty() {
            text.push_str("ここをクリックして指示を入力");
        }
        let visible: String = text
            .chars()
            .rev()
            .take(60)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.wrap(
            rect(1130., 201., 264., 66.),
            &visible,
            if e.typing { GREEN } else { LIGHT },
            true,
        )?;
        self.group(
            rect(1120., 281., 284., 36.),
            [
                ("依頼を作成", Action::Request, false),
                ("指示をコピー", Action::Copy, false),
            ],
        )?;
        self.line([1120., 336.], [1404., 336.], 1., BUTTON);
        let count = e.review.pending().count();
        if let Some(k) = e.current() {
            let r = &e.review.data().requests[k];
            let chosen = e.candidate.as_ref().map_or(&[][..], |c| c.keys());
            let selected = chosen.iter().any(|x| x == k);
            self.tag(
                1120.,
                350.,
                &format!(
                    "提案  {} / {}   ・   {} 件選択",
                    e.part + 1,
                    count,
                    chosen.len()
                ),
            )?;
            self.button(rect(1120., 384., 38., 36.), "‹", Action::Part(-1), false)?;
            self.label(rect(1166., 384., 192., 36.), k, 16., LIGHT, true)?;
            self.button(rect(1366., 384., 38., 36.), "›", Action::Part(1), false)?;
            let p = r.proposal.as_ref().ok_or("missing proposal")?;
            let lines: String = format!("{}  {}", p.summary, p.reason)
                .chars()
                .take(100)
                .collect();
            self.wrap(rect(1120., 432., 284., 66.), &lines, LIGHT, false)?;
            self.group(
                rect(1120., 503., 284., 34.),
                [
                    (
                        if selected {
                            "選択中"
                        } else {
                            "選択に追加"
                        },
                        Action::Select,
                        selected,
                    ),
                    ("場所を表示", Action::Focus, false),
                ],
            )?;
            self.group(
                rect(1120., 545., 284., 34.),
                [
                    ("変更前", Action::Compare(false), !e.after),
                    ("変更後", Action::Compare(true), e.after),
                ],
            )?;
            self.button(
                rect(1120., 588., 284., 40.),
                "選択した案を採用",
                Action::Accept,
                e.after,
            )?;
            self.group(
                rect(1120., 641., 284., 36.),
                [
                    ("この案を見送る", Action::Reject(false), false),
                    ("再提案を依頼", Action::Reject(true), false),
                ],
            )?;
        } else {
            self.tag(
                1120.,
                354.,
                &format!(
                    "受信待ち    /    {}",
                    e.last_request.as_deref().unwrap_or("新規案件")
                ),
            )?;
            self.wrap(rect(1120.,398.,284.,192.),"依頼を作成したら、指示をコピーして Codex のチャットに貼り付けます。案が届くと、ここで比較と部分採用ができます。",LIGHT,false)?;
        }
        Ok(())
    }
    pub(super) fn project(lens: Lens, g: &TerrainDetail, p: [f32; 2]) -> Option<[f32; 2]> {
        let [r, u, f] = lens.axes();
        let v = Vec3::new(p[0], g.height(p)? + 0.03, p[1]) - lens.eye;
        let z = v.dot(f);
        if z < 0.1 {
            return None;
        }
        let scale = 0.5 * SIZE[1] * camera::FOCAL / z;
        Some([
            0.5 * SIZE[0] + scale * v.dot(r),
            0.5 * SIZE[1] - scale * v.dot(u),
        ])
    }
    fn outline(&mut self, e: &Editor, lens: Lens, g: &TerrainDetail) {
        let project = |p| Self::project(lens, g, p).filter(|q| self.canvas(*q));
        let Some(at) = (if e.review_tab { Some(e.focus) } else { e.aim }) else {
            return;
        };
        let mut loop_points = [None; 65];
        for (i, p) in loop_points.iter_mut().enumerate() {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 64.).sin_cos();
            *p = project([at[0] + c * e.radius, at[1] + s * e.radius]);
        }
        let accent = if e.review_tab { GOLD } else { GREEN };
        for pair in loop_points.windows(2) {
            if let [Some(a), Some(b)] = *pair {
                self.line(a, b, 3.4, DARK);
                self.line(a, b, 1.55, accent);
            }
        }
        let stride = e.path.len().div_ceil(512).max(1);
        for (k, chunk) in e.path.chunks(stride).enumerate() {
            let first = k * stride;
            let pair = [chunk[0], e.path[(first + stride).min(e.path.len() - 1)]];
            if let [Some(a), Some(b)] = [pair[0], pair[1]].map(|p| Self::project(lens, g, p))
                && self.canvas(a)
                && self.canvas(b)
            {
                self.line(a, b, 3., GOLD);
            }
        }
        if let Some(p) = Self::project(lens, g, at)
            && self.canvas(p)
        {
            self.fill(rect(p[0] - 4., p[1] - 4., 8., 8.), accent, 4.);
        }
    }
    pub(super) fn update(
        &mut self,
        e: &Editor,
        lens: Lens,
        sound: &ambience::Sound,
        water: &sashiko::environment::water::TerrainWater,
        ground: &sashiko::landscape::TerrainRuntime,
        r: &mut WindowRenderer,
    ) -> Result<()> {
        let g = &ground.detail;
        if e.dirty {
            self.layout(e, sound)?;
        }
        self.draws.truncate(self.base);
        if self.visible && e.mode == Mode::Edit {
            if !e.rocks.active
                || !matches!(
                    e.rocks.tool,
                    rocks::Tool::Select | rocks::Tool::Move | rocks::Tool::Stamp
                )
            {
                self.outline(e, lens, g);
            }
            if e.rocks.active {
                self.stone_outline(e, lens, g);
            }
            if e.layers && e.survey > 0 {
                self.overview(e, water, ground);
            }
            if e.planting.is_some()
                && let Some(p) = e
                    .review
                    .cook()
                    .document()
                    .scene
                    .plants
                    .iter()
                    .find(|p| Some(p.id) == e.selected)
                && let Some([x, y]) = Self::project(lens, g, p.xz)
                && self.canvas([x, y])
            {
                self.fill(rect(x - 5., y - 5., 10., 10.), GOLD, 5.);
            }
        }
        self.list
            .replace(&self.draws)
            .map_err(|e| format!("UI capacity {}", e.required))?;
        if e.dirty
            && self
                .glyphs
                .as_ref()
                .is_none_or(|(a, _)| !a.covers(&self.list))
        {
            let atlas = GlyphAtlas::prepare(PAGE, PAGE, &self.layouts)
                .map_err(|_| "terrain glyph capacity")?;
            if !r.wait_idle(WAIT)? {
                return Err("waiting for glyph atlas".into());
            }
            let image = textures::upload(r, atlas.desc(), atlas.pixels())?;
            self.glyphs = Some((atlas, image));
        }
        Ok(())
    }
    pub(in super::super) fn draw(
        &mut self,
        frame: &mut Frame<'_>,
        swatches: &ManagedImage,
    ) -> Result<()> {
        let (atlas, image) = self.glyphs.as_ref().ok_or("missing terrain glyphs")?;
        frame.compose_surface(|g, target, extent, scene, program| {
            let resource = g.import_image("terrain glyphs", image.snapshot())?;
            let page = g.image_view(resource, 0, 0)?;
            let preview =
                if self.visible && self.hit.iter().any(|(_, a)| matches!(a, Action::Style(_))) {
                    let image = g.import_image("ground swatches", swatches.snapshot())?;
                    Some(g.image_view(image, 4, 0)?)
                } else {
                    None
                };
            let surface = Surface {
                target,
                extent,
                logical_size: SIZE,
                program,
                atlas: page,
            };
            self.surface.record(g, surface, &self.list, |id| match id {
                ImageId::Glyph(key) => atlas.resolve(page, key),
                ImageId::Asset(id @ 1..=5) => {
                    let k = (id - 1) as usize;
                    Some(ResolvedImage {
                        view: preview?,
                        uv: rect(
                            ((k % 3) as f32 + 0.18) / 3.,
                            ((k / 3) as f32 + 0.3) / 2.,
                            0.64 / 3.,
                            0.40 / 2.,
                        ),
                    })
                }
                ImageId::Asset(_) => Some(ResolvedImage {
                    view: scene?,
                    uv: Rect::UNIT,
                }),
            })?;
            Ok(())
        })
    }
}

impl Panel {
    fn layer_list(&mut self, e: &Editor) -> Result<()> {
        use Action::*;
        let layers = &e.review.cook().document().layers;
        let pos = layers.iter().position(|l| l.id == e.layer).unwrap_or(0);
        let row = |n: f32| rect(36., 104. + n * 36., 222., 31.);
        self.group(
            row(0.),
            [
                ("‹", Layer(-1), false),
                ("層を追加", Add, false),
                ("›", Layer(1), false),
            ],
        )?;
        for (k, l) in layers
            .iter()
            .skip(pos.saturating_sub(1))
            .take(3)
            .enumerate()
        {
            self.button(
                row(k as f32 + 1.),
                &format!(
                    "{}   {:.0}%",
                    l.name.chars().take(12).collect::<String>(),
                    l.opacity * 100.
                ),
                Pick(l.id),
                l.id == e.layer,
            )?;
        }
        self.group(
            row(4.),
            [
                ("上へ", Order(-1), false),
                ("下へ", Order(1), false),
                ("複製", Duplicate, false),
            ],
        )?;
        self.group(
            row(5.),
            [("名前を貼付", Rename, false), ("削除", Delete, false)],
        )?;
        self.group(
            row(6.),
            [
                ("濃度 −", Opacity(-1), false),
                ("＋", Opacity(1), false),
                (
                    "マスク",
                    Mask,
                    layers.get(pos).is_some_and(|l| l.mask.is_some()),
                ),
            ],
        )?;
        self.group(
            row(7.),
            [
                ("調査", Inspect, !e.geology && !e.protect),
                ("保護", Protect, e.protect),
                ("土壌", Geology, e.geology),
            ],
        )?;
        for (i, (name, value, down, up)) in [
            ("硬さ", e.strength, Strength(-1), Strength(1)),
            ("透水", e.feather, Feather(-1), Feather(1)),
            ("深さ", e.power, Power(-1), Power(1)),
            ("半径", e.radius, Radius(-1), Radius(1)),
        ]
        .into_iter()
        .enumerate()
        {
            self.group(
                row(8. + i as f32),
                [
                    (&format!("{name} {value:.1} −"), down, false),
                    ("＋", up, false),
                ],
            )?;
        }
        self.group(
            row(12.),
            [
                (&format!("道・川 点 {} ‹", e.node + 1), Node(-1), false),
                ("›", Node(1), false),
            ],
        )?;
        self.group(
            row(13.),
            [
                ("移動", NodeMove, false),
                ("幅", NodeWidth, false),
                ("深さ", NodeDepth, false),
            ],
        )?;
        self.group(
            row(14.),
            [
                ("高さ −", NodeHeight(-1), false),
                ("高さ ＋", NodeHeight(1), false),
            ],
        )?;
        self.group(
            row(15.),
            [
                ("素材ライブラリ", Library, false),
                (
                    ["広域表示", "保護", "飽和", "傾斜", "集水", "水深"][e.survey],
                    Map,
                    e.survey != 0,
                ),
            ],
        )?;
        Ok(())
    }
}

impl Panel {
    fn plant_tools(&mut self, e: &Editor) -> Result<()> {
        use Action::*;
        let row = |n: f32| rect(36., 104. + n * 36., 222., 31.);
        self.group(
            row(14.5),
            [
                (
                    "樹木・草花",
                    PlantTool(0),
                    e.planting.is_some_and(|v| v < 5),
                ),
                ("立体草", PlantTool(5), e.planting.is_some_and(|v| v >= 5)),
            ],
        )?;
        if let Some(tool @ 5..) = e.planting {
            self.tag(36., 104., "立体草   /   地表と個別に指定")?;
            let name = ["主群落", "ノシバ", "チガヤ"][e.grass_slot];
            self.group(
                row(1.),
                [
                    ("‹", PlantSetting(8, -1), false),
                    (name, Library, false),
                    ("›", PlantSetting(8, 1), false),
                ],
            )?;
            let layout = e.review.cook().document().scene.meadow.as_ref();
            self.button(
                row(2.),
                layout.map_or("素材ライブラリ", |m| m.stands[e.grass_slot].as_str()),
                Library,
                false,
            )?;
            for (k, label) in [
                format!("半径 {:.1} m", e.radius),
                format!("密度 {}%", e.grass_density),
                format!("チガヤ {}%", e.grass_cogon),
            ]
            .iter()
            .enumerate()
            {
                let y = 216. + 36. * k as f32;
                let index = [0, 6, 7][k];
                self.button(
                    rect(36., y, 128., 31.),
                    label,
                    PlantTool(if k == 0 { tool } else { k as u8 + 4 }),
                    k > 0 && tool == k as u8 + 4,
                )?;
                self.button(rect(170., y, 40., 31.), "−", PlantSetting(index, -1), false)?;
                self.button(rect(216., y, 40., 31.), "＋", PlantSetting(index, 1), false)?;
            }
            self.group(
                row(6.3),
                [
                    ("除外", PlantTool(7), tool == 7),
                    ("除外を解除", PlantTool(10), tool == 10),
                ],
            )?;
            self.tag(36., 369., "指定を消して自動に戻す")?;
            self.group(
                row(8.2),
                [
                    ("密度", PlantTool(8), tool == 8),
                    ("草種", PlantTool(9), tool == 9),
                    ("全て", PlantTool(11), tool == 11),
                ],
            )?;
            let status = |v: Option<u8>| v.map_or("自動".into(), |p| format!("指定 {p}%"));
            self.tag(36., 453., "カーソル位置の設定")?;
            self.tag(
                36.,
                487.,
                &format!("密度      {}", status(e.grass_here.density)),
            )?;
            self.tag(
                36.,
                521.,
                &format!("チガヤ   {}", status(e.grass_here.cogon)),
            )?;
            self.tag(
                36.,
                555.,
                if e.grass_here.excluded {
                    "除外中"
                } else {
                    "除外なし"
                },
            )?;
            if let Some(next) = other_season(&e.review.cook().document().scene) {
                let label = if next == AUTUMN {
                    "夏 → 秋のススキ　Y"
                } else {
                    "秋 → 夏のススキ　Y"
                };
                self.button(row(13.4), label, SwitchSeason, false)?;
            }
            return self.button(row(15.5), "地形ブラシに戻る", Plants, false);
        }
        let p = &e.plant;
        let plants = &e.review.cook().document().scene.plants;
        self.tag(36., 104., &format!("植生   {} 個体", plants.len()))?;
        self.button(
            row(1.),
            if p.asset.is_empty() {
                "素材ライブラリ"
            } else {
                &p.asset
            },
            Library,
            false,
        )?;
        self.group(
            row(2.),
            [
                ("単体", PlantTool(0), e.planting == Some(0)),
                ("散布", PlantTool(1), e.planting == Some(1)),
                ("消去", PlantTool(2), e.planting == Some(2)),
            ],
        )?;
        for (i, text) in [
            format!("半径 {:.2} m", e.radius),
            format!("密度 {:.2} /㎡", p.density),
            format!("間隔 {:.2} m", p.spacing),
            format!("最小 {:.2}", p.min),
            format!("最大 {:.2}", p.max),
            format!("種 {}", p.seed),
        ]
        .iter()
        .enumerate()
        {
            let y = 216. + 36. * i as f32;
            self.tag(36., y, text)?;
            self.button(rect(170., y, 40., 29.), "−", PlantSetting(i, -1), false)?;
            self.button(rect(216., y, 40., 29.), "＋", PlantSetting(i, 1), false)?;
        }
        self.group(
            row(9.5),
            [
                ("選択", PlantTool(3), e.planting == Some(3)),
                ("移動", PlantTool(4), e.planting == Some(4)),
            ],
        )?;
        let chosen = plants.iter().find(|x| Some(x.id) == e.selected);
        self.tag(
            36.,
            485.,
            &chosen.map_or("未選択".to_owned(), |x| {
                format!("#{}   {}", x.id, x.asset)
            }),
        )?;
        self.group(
            row(11.5),
            [
                ("回転 −", PlantAdjust(-1), false),
                ("回転 ＋", PlantAdjust(1), false),
            ],
        )?;
        self.group(
            row(12.5),
            [
                ("縮小", PlantAdjust(-2), false),
                ("拡大", PlantAdjust(2), false),
            ],
        )?;
        self.group(
            row(13.5),
            [
                ("割り当て", PlantAdjust(3), false),
                ("削除", PlantAdjust(4), false),
            ],
        )?;
        self.button(row(15.5), "地形ブラシに戻る", Plants, false)
    }
    fn overview(
        &mut self,
        e: &Editor,
        water: &sashiko::environment::water::TerrainWater,
        ground: &sashiko::landscape::TerrainRuntime,
    ) {
        let map = water.map();
        let [width, height] = map.dimensions();
        let step = width.max(height).div_ceil(24);
        let scale = 280. / width.max(height) as f32;
        let px = step as f32 * scale;
        self.fill(
            rect(
                288.,
                91.,
                width as f32 * scale + 8.,
                height as f32 * scale + 8.,
            ),
            DARK,
            4.,
        );
        for (i, soil) in water.soil_water().enumerate() {
            let x = i % width;
            let y = i / width;
            if !x.is_multiple_of(step) || !y.is_multiple_of(step) {
                continue;
            }
            let c = &map.cells()[i];
            let value = match e.survey {
                1 => e
                    .review
                    .cook()
                    .protection(map.center(i))
                    .unwrap_or_default(),
                2 => soil.saturation,
                3 => c.slope.atan() / std::f32::consts::FRAC_PI_2,
                4 => c.catchment_m2.ln_1p() / 12.,
                _ => ground
                    .contact(map.center(i), water.ponds())
                    .map_or(0., |(_, depth)| depth * 20.),
            }
            .clamp(0., 1.);
            let color = ((32. + 214. * value) as u32) << 16
                | ((70. + 151. * value) as u32) << 8
                | (142. - 70. * value) as u32;
            self.fill(
                rect(
                    292. + x as f32 * scale,
                    95. + y as f32 * scale,
                    px.min((width - x) as f32 * scale),
                    px.min((height - y) as f32 * scale),
                ),
                color,
                0.,
            );
        }
    }
}
