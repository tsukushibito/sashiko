use super::{Menu, Page, Result};
#[cfg(feature = "editor")]
mod survey;
use crate::{Game, Phase, angle, valley::*, wrap};
use sashiko_renderer_pbr::{
    Frame,
    canvas::{Layer, Paint},
    core::graph::{ImageView, ImportImage, RasterRect},
};
use std::{collections::BTreeMap, path::Path};

const GOLD: [f32; 4] = [0.99, 0.57, 0.17, 1.];
const INK: [f32; 4] = [0.006, 0.015, 0.025, 0.86];
const JADE: [f32; 4] = [0.12, 0.88, 0.79, 1.];
const RED: [f32; 4] = [0.93, 0.09, 0.04, 1.];

pub struct Hud {
    glyphs: BTreeMap<char, usize>,
    layers: Vec<Layer>,
    unit: f32,
    width: f32,
}
impl Hud {
    pub fn new(root: &Path) -> Result<Self> {
        let chars = std::fs::read_to_string(root.join("alphabet.txt"))?;
        let glyphs = chars.chars().enumerate().map(|(i, c)| (c, i)).collect();
        Ok(Self {
            glyphs,
            layers: Vec::with_capacity(if cfg!(feature = "editor") { 512 } else { 256 }),
            unit: 1.,
            width: 1280.,
        })
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
        let s = self.unit;
        let [r, g, b, a] = c;
        self.layers.push(Layer {
            paint: Paint::Color([r * a, g * a, b * a, a]),
            rect: RasterRect::new(
                (x * s) as u32,
                (y * s) as u32,
                (w * s).ceil().max(1.) as u32,
                (h * s).ceil().max(1.) as u32,
            ),
            clip: None,
        });
    }
    fn text(&mut self, view: ImageView, mut x: f32, y: f32, size: f32, text: &str) {
        let s = size * self.unit;
        for ch in text.chars() {
            let w = if ch.is_ascii() { 0.49 } else { 0.78 } * size;
            if (x + size) <= self.width
                && !ch.is_whitespace()
                && let Some(&n) = self.glyphs.get(&ch)
            {
                let left = ((x + (w - size) * 0.5) * self.unit).round();
                let top = (y * self.unit).round();
                let origin = [left - (n % 32) as f32 * s, top - (n / 32) as f32 * s];
                self.layers.push(Layer {
                    paint: Paint::MappedImage {
                        view,
                        origin,
                        size: [s * 32.; 2],
                    },
                    rect: RasterRect::new(
                        left as u32,
                        top as u32,
                        s.ceil() as u32,
                        s.ceil() as u32,
                    ),
                    clip: None,
                });
            }
            x += w;
        }
    }
    pub fn draw(
        &mut self,
        frame: &mut Frame<'_>,
        atlas: &ImportImage,
        g: &Game,
        m: &Menu,
    ) -> Result<()> {
        let [w, h] = frame.output_extent();
        self.unit = (h as f32 / 720.).min(w as f32 / 1280.);
        self.width = w as f32 / self.unit;
        self.layers.clear();
        let handle = frame.graph().import_image("valley type", atlas)?;
        let v = frame.graph().image_view(handle, 0, 0)?;
        if m.page == Page::Play {
            if !m.editing() {
                self.play(v, g, m);
            }
            #[cfg(feature = "editor")]
            if let Some(editor) = &m.editor {
                self.survey(v, g, editor);
            }
        } else {
            self.menu(v, m);
        }
        frame.draw_overlay(&self.layers)?;
        Ok(())
    }
    fn menu(&mut self, v: ImageView, m: &Menu) {
        let wide = m.page == Page::Help;
        let edge = if wide { 855. } else { 550. };
        self.rect(0., 0., self.width, 720., [0.005, 0.011, 0.016, 0.19]);
        for j in 0..100 {
            let frac = j as f32 / 100.;
            let a = (edge * frac * self.unit).round();
            let b = (edge * (j + 1) as f32 * self.unit / 100.).round();
            self.rect(
                (a + 0.1) / self.unit,
                0.,
                (b - a - 0.1) / self.unit,
                720.,
                [0.006, 0.013, 0.019, 0.93 * (1. - frac * frac)],
            );
        }
        self.rect(74., 91., 46., 3., GOLD);
        self.text(v, 135., 81., 22., "S A S H I K O     /     0 1");
        let title = match m.page {
            Page::Title => "残響の谷",
            Page::Help => "旅の手引き",
            Page::Pause => "休息",
            Page::Options => "設定",
            Page::Confirm => "新しい旅",
            Page::Defeat => "途絶えた響き",
            Page::End => "谷の記録",
            Page::Play => "",
        };
        self.text(
            v,
            70.,
            114.,
            if m.page == Page::Title { 87. } else { 65. },
            title,
        );
        self.text(
            v,
            76.,
            213.,
            22.,
            match m.page {
                Page::Title => "E C H O E S   O F   T H E   V A L L E Y",
                Page::Confirm => "現在の記録を上書きします",
                Page::End => "三つの遺跡を巡り、失われた響きを持ち帰った。",
                Page::Defeat => "倒れる直前の記録から探索を再開できます",
                Page::Options => "左右で変更　設定は自動で保存されます",
                _ => "ECHOES OF THE VALLEY",
            },
        );
        if wide {
            let keys = if m.pad {
                [
                    "左スティック   移動・押し込みで走る",
                    "右スティック   視点・押し込みで注視",
                    "A   跳ぶ     B   回避     X   共鳴     Y   調べる",
                    "LB   道しるべ     Menu   休息",
                ]
            } else {
                [
                    "WASD   移動     Shift   走る     マウス   視点",
                    "Space   跳ぶ     Ctrl   回避     右クリック   注視",
                    "左クリック   共鳴     E   調べる",
                    "Tab   道しるべ     Esc   休息",
                ]
            };
            for (j, s) in keys.iter().enumerate() {
                self.text(v, 79., 275. + 38. * j as f32, 24., s);
            }
            self.text(
                v,
                79.,
                453.,
                22.,
                "花の道をたどり、共鳴で隠れた紋章を探そう。",
            );
            self.text(
                v,
                79.,
                489.,
                22.,
                "守護者が赤く光ったら回避。青い光に近づいて共鳴。",
            );
        }
        if m.page == Page::End {
            self.text(v, 78., 294., 26., "空の石は、もう沈黙していない。");
            self.text(v, 78., 365., 21., "DESIGN   /   SASHIKO");
            self.text(v, 78., 396., 21., "LANDSCAPE   /   POLY HAVEN");
            self.text(v, 78., 427., 21., "TYPE   /   NOTO SANS JP");
        }
        for (j, item) in m.items().iter().enumerate() {
            let y = if wide || m.page == Page::End {
                556.
            } else {
                302. + j as f32 * 55.
            };
            if j == m.row {
                self.rect(73., y, 323., 45., [0.68, 0.38, 0.12, 0.32]);
                self.rect(73., y, 4., 45., GOLD);
            }
            self.text(v, 96., y + 7., 29., item.label());
            if m.page == Page::Options {
                if j < 2 {
                    for k in 0..10 {
                        let on = k < if j == 0 {
                            m.settings.volume
                        } else {
                            m.settings.sensitivity
                        };
                        self.rect(
                            231. + k as f32 * 14.,
                            y + 17.,
                            9.,
                            10.,
                            if on { GOLD } else { INK },
                        );
                    }
                } else if *item == crate::menu::Item::Quality {
                    self.text(
                        v,
                        238.,
                        y + 7.,
                        25.,
                        if m.settings.high {
                            "高画質"
                        } else {
                            "標準"
                        },
                    );
                } else if *item == crate::menu::Item::FrameThread {
                    let requested = m.settings.frame_thread;
                    self.text(v, 238., y + 7., 25., crate::menu::cpu_label(requested));
                    if requested != m.applied_cpu {
                        self.text(v, 78., 596., 21., "この PC は OS 自動で動作");
                    } else if j == m.row {
                        use sashiko::FrameThreadPolicy::*;
                        let hint = match requested {
                            System => "コアと動作速度を Windows が選択",
                            HighQos => "速度を優先　コアは Windows が選択",
                            CpuSets => "高速コアの中から Windows が選択",
                        };
                        self.text(v, 78., 596., 21., hint);
                    }
                }
            }
        }
        self.text(
            v,
            75.,
            658.,
            20.,
            if m.pad {
                "十字キー   選択     A   決定     B   戻る"
            } else {
                "↑ ↓   選択     Enter   決定     Esc   戻る"
            },
        );
    }
    fn play(&mut self, v: ImageView, g: &Game, m: &Menu) {
        let center = self.width / 2.;
        let (p, title) = g.goal();
        self.rect(32., 31., 413., 74., INK);
        self.rect(32., 31., 3., 74., GOLD);
        self.text(v, 49., 39., 23., title);
        for j in 0..3 {
            self.rect(
                51. + 38. * j as f32,
                78.,
                32.,
                6.,
                if g.progress.blooms.contains(j) {
                    JADE
                } else {
                    [0.19, 0.2, 0.21, 1.]
                },
            );
        }
        self.rect(
            182.,
            78.,
            64.,
            6.,
            if g.progress.canyon {
                JADE
            } else {
                [0.19, 0.2, 0.21, 1.]
            },
        );
        for j in 0..4 {
            self.rect(41. + 46. * j as f32, 648., 40., 8., INK);
            if j < g.hp {
                self.rect(43. + 46. * j as f32, 650., 36., 4., GOLD);
            }
        }
        if g.beacon > 0 {
            let offset = wrap(angle(at(p) - g.player) - g.yaw);
            self.rect(center - 140., 39., 280., 36., INK);
            self.text(
                v,
                center - 103.,
                45.,
                22.,
                if offset.abs() < 0.22 {
                    "正面に目標"
                } else if offset > 0. {
                    "右へ向く   >>"
                } else {
                    "<<   左へ向く"
                },
            );
            let d = dist(g.player, p).round().clamp(0., 999.) as u16;
            let digits = [
                b'0' + (d / 100) as u8,
                b'0' + (d / 10 % 10) as u8,
                b'0' + (d % 10) as u8,
                b' ',
                b'm',
            ];
            let distance = std::str::from_utf8(&digits).expect("ASCII distance");
            self.text(v, center + 52., 45., 22., distance);
            self.rect(center + offset * 42., 78., 6., 12., GOLD);
        }
        if g.near(ARENA, 31.) && g.progress.unlocked() && g.progress.seals < 3 {
            self.rect(self.width - 381., 31., 350., 60., INK);
            let (hue, s) = match g.sentinel.phase {
                Phase::Windup if g.sentinel.ticks >= 43 => (RED, "今、回避！"),
                Phase::Windup => (GOLD, "守護者が構えている"),
                Phase::Exposed => (JADE, "近づいて共鳴！"),
                _ => (GOLD, "石の守護者"),
            };
            self.text(v, self.width - 324., 37., 24., s);
            for j in 0..3 - g.progress.seals {
                self.rect(self.width - 351. + j as f32 * 100., 73., 90., 6., hue);
            }
        }
        if g.near(BELLS[1], 25.) && !g.progress.bridge {
            self.rect(center - 170., 437., 340., 76., INK);
            self.text(
                v,
                center - 149.,
                447.,
                20.,
                "共鳴で旋律を聴く　西から  低  中  高",
            );
            for (j, n) in MELODY.iter().enumerate() {
                if g.tune == 0 && j >= g.note {
                    continue;
                }
                if g.tune > 0 && j > (180 - g.tune as usize) / 36 {
                    continue;
                }
                self.text(
                    v,
                    center - 107. + j as f32 * 48.,
                    473.,
                    23.,
                    ["低", "中", "高"][*n],
                );
            }
        }
        let hint = if g.timeout > 0 {
            g.message
        } else if let Some(target) = g.interaction() {
            target.hint()
        } else if g.near(ARENA, 32.) && !g.progress.unlocked() {
            "花と渓谷の紋章が必要だ"
        } else {
            ""
        };
        if !hint.is_empty() {
            self.rect(center - 279., 558., 558., 54., INK);
            self.text(
                v,
                center - hint.chars().count() as f32 * 9.36,
                571.,
                24.,
                hint,
            );
        }
        self.rect(self.width - 642., 642., 611., 45., INK);
        self.text(
            v,
            self.width - 628.,
            654.,
            17.,
            if m.pad {
                "X 共鳴   Y 調べる   B 回避   A 跳ぶ   LB 道しるべ   Menu 休息"
            } else {
                "左クリック 共鳴   E 調べる   Ctrl 回避   Space 跳ぶ   Tab 方角  Esc 休息"
            },
        );
    }
}
