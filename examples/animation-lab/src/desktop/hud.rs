use super::{Mode, Player, Result, SPEED};
use sashiko_renderer::{
    Frame,
    canvas::{Layer, Paint},
    core::graph::{ImageDesc, ImageView, ImportImage, RasterRect},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
};

const CELL: usize = 64;
const SIDE: usize = 16;
const EM: f32 = 42.;
const INK: [f32; 4] = [0.008, 0.014, 0.026, 0.97];
const MINT: [f32; 4] = [0.046, 0.83, 0.69, 1.];
const GOLD: [f32; 4] = [0.95, 0.47, 0.12, 1.];
const BLUE: [f32; 4] = [0.025, 0.18, 0.22, 1.];
const DIM: [f32; 4] = [0.048, 0.078, 0.115, 1.];

struct Glyph {
    slot: usize,
    advance: f32,
}

pub struct Hud {
    glyphs: BTreeMap<char, Glyph>,
    layers: Vec<Layer>,
    buffer: String,
    unit: f32,
    width: f32,
    height: f32,
}

impl Hud {
    pub fn load() -> Result<(Self, (ImageDesc, Vec<u8>))> {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../renderer-scenes/assets/gui/NotoSansJP-Regular.otf"
        ))?;
        let font = FontRef::from_index(&bytes, 0).ok_or("invalid lab font")?;
        let mut cache = ScaleContext::new();
        let mut scaler = cache.builder(font).size(EM).build();
        let metrics = font.glyph_metrics(&[]).scale(EM);
        let chars = (' '..='~')
            .chain(include_str!("hud.rs").chars().filter(|c| !c.is_ascii()))
            .collect::<BTreeSet<_>>();
        let mut glyphs = BTreeMap::new();
        let size = CELL * SIDE;
        let mut bitmap = vec![0; size * size * 4];
        if chars.len() > SIDE * SIDE {
            return Err("lab font atlas is full".into());
        }
        for (slot, ch) in chars.into_iter().enumerate() {
            let id = font.charmap().map(ch);
            glyphs.insert(
                ch,
                Glyph {
                    slot,
                    advance: metrics.advance_width(id),
                },
            );
            if ch.is_whitespace() {
                continue;
            }
            let image = Render::new(&[Source::Outline])
                .render(&mut scaler, id)
                .ok_or("missing glyph")?;
            let p = image.placement;
            let left = usize::try_from(9 + p.left)?;
            let top = usize::try_from(48 - p.top)?;
            if left + p.width as usize >= CELL || top + p.height as usize >= CELL {
                return Err("glyph exceeds slot".into());
            }
            let x = slot % SIDE * CELL + left;
            let y = slot / SIDE * CELL + top;
            for (i, &alpha) in image.data.iter().enumerate() {
                let pixel = (y + i / p.width as usize) * size + x + i % p.width as usize;
                bitmap[pixel * 4..pixel * 4 + 4].fill(alpha);
            }
        }
        let hud = Self {
            glyphs,
            layers: Vec::with_capacity(512),
            buffer: String::with_capacity(128),
            unit: 1.,
            width: 1280.,
            height: 720.,
        };
        Ok((hud, (ImageDesc::rgba8(size as u32, size as u32), bitmap)))
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, [r, g, b, a]: [f32; 4]) {
        let s = self.unit;
        self.layers.push(Layer {
            paint: Paint::Color([r * a, g * a, b * a, a]),
            rect: RasterRect::new(
                (x * s).round() as u32,
                (y * s).round() as u32,
                (w * s).ceil().max(1.) as u32,
                (h * s).ceil().max(1.) as u32,
            ),
            clip: None,
        });
    }

    fn text(&mut self, view: ImageView, x: f32, y: f32, em: f32, text: &str) {
        let scale = self.unit * em / EM;
        let size = CELL as f32 * scale;
        let mut left = self.unit * x - 9. * scale;
        let top = (self.unit * y - 11. * scale).round();
        for ch in text.chars() {
            let glyph = &self.glyphs[&ch];
            if !ch.is_whitespace() {
                self.layers.push(Layer {
                    paint: Paint::MappedImage {
                        view,
                        origin: [
                            left.round() - (glyph.slot % SIDE) as f32 * size,
                            top - (glyph.slot / SIDE) as f32 * size,
                        ],
                        size: [size * SIDE as f32; 2],
                    },
                    rect: RasterRect::new(
                        left.round() as u32,
                        top as u32,
                        size.ceil().max(1.) as u32,
                        size.ceil().max(1.) as u32,
                    ),
                    clip: None,
                });
            }
            left += (glyph.advance + 0.6) * scale;
        }
    }

    fn value(&mut self, view: ImageView, x: f32, y: f32, em: f32, args: std::fmt::Arguments<'_>) {
        let mut buf = std::mem::take(&mut self.buffer);
        buf.clear();
        buf.write_fmt(args).unwrap();
        self.text(view, x, y, em, &buf);
        self.buffer = buf;
    }

    pub(super) fn draw(
        &mut self,
        frame: &mut Frame<'_>,
        atlas: &ImportImage,
        p: &Player<'_>,
    ) -> Result<()> {
        let [w, h] = frame.scene_view().extent;
        self.unit = (h as f32 / 720.).min(w as f32 / 1280.);
        self.width = w as f32 / self.unit;
        self.height = h as f32 / self.unit;
        self.layers.clear();
        let token = frame.graph().import_image("motion lab type", atlas)?;
        let v = frame.graph().image_view(token, 0, 0)?;
        let lab = &p.lab;
        self.rect(0., 0., self.width, 62., INK);
        for i in 0..3 {
            self.rect(
                30. + i as f32 * 8.,
                [29., 18., 25.][i],
                4.,
                [10., 24., 14.][i],
                MINT,
            );
        }
        self.text(v, 66., 20., 18., "SASHIKO   /   Motion Lab");
        for (i, (mode, label)) in [
            (Mode::Human, "H    人型"),
            (Mode::Quadruped, "Q    四足型"),
            (Mode::Target, "T    目標補正"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = self.width * 0.5 - 195. + i as f32 * 130.;
            if lab.mode == mode {
                self.rect(x, 0., 130., 60., BLUE);
                self.rect(x, 59., 130., 3., MINT);
            }
            self.text(v, x + 22., 21., 16., label);
        }
        self.text(
            v,
            self.width - 245.,
            22.,
            14.,
            if p.bones {
                "B   骨格 ON"
            } else {
                "B   骨格 OFF"
            },
        );
        self.text(v, self.width - 114., 22., 14., "ドラッグ 回転");
        if let Some(t) = &lab.trial {
            let (d, a) = t.error();
            self.rect(28., 84., 319., 102., INK);
            self.rect(28., 84., 4., 102., if t.blocked() { GOLD } else { MINT });
            let state = if t.blocked() {
                "衝突で中断"
            } else if t.warp.is_cancelled() {
                "中断"
            } else if lab.tick >= t.end {
                "到達"
            } else {
                "補正中"
            };
            self.text(v, 50., 100., 17., state);
            if let Some(dist) = t.touch {
                self.value(
                    v,
                    180.,
                    100.,
                    15.,
                    format_args!("指先  {:.2} mm", dist * 1000.),
                );
            }
            self.value(
                v,
                50.,
                137.,
                21.,
                format_args!("{:.1} cm     /     {:.1} deg", d * 100., a),
            );
            self.rect(self.width - 290., 84., 260., 102., INK);
            for (i, (color, label)) in [(GOLD, "元の軌跡"), (MINT, "補正後の軌跡")]
                .into_iter()
                .enumerate()
            {
                let y = 105. + i as f32 * 34.;
                self.rect(self.width - 266., y + 10., 26., 3., color);
                self.text(v, self.width - 226., y, 15., label);
            }
        } else {
            let is_quad = lab.mode == Mode::Quadruped;
            let names = if is_quad {
                ["Fox", "German Shepherd"]
            } else {
                ["Primary", "Traveller"]
            };
            for (i, actor) in lab.pair().iter().enumerate() {
                let x = self.width * (if i == 0 { 0.25 } else { 0.75 }) - 140.;
                self.rect(x, 82., 280., 44., INK);
                self.rect(x, 82., 4., 44., [GOLD, MINT][i]);
                self.text(v, x + 18., 94., 16., names[i]);
                self.value(
                    v,
                    x + 190.,
                    96.,
                    14.,
                    format_args!("{} 関節", actor.set.rig().skeleton().joint_count()),
                );
                let y = self.height - 134.;
                if lab.plant {
                    self.rect(x + 62., y, 156., 32., INK);
                    self.text(v, x + 76., y + 8., 13., "接地");
                    for (leg, foot) in actor.feet.feet().enumerate() {
                        let color = if foot.limited {
                            GOLD
                        } else if foot.target.is_some() {
                            [0.42, 0.90, 0.14, 1.]
                        } else {
                            DIM
                        };
                        let n = actor.feet.feet().len() as f32;
                        self.rect(
                            x + 121. + (leg as f32) * 82. / n,
                            y + 11.,
                            82. / n - 4.,
                            10.,
                            color,
                        );
                    }
                }
            }
        }
        let top = self.height - 88.;
        self.rect(0., top, self.width, 88., INK);
        self.rect(0., top, self.width, 3., DIM);
        let f = lab.tick as f32 / lab.duration() as f32;
        self.rect(0., top, self.width * f, 3., MINT);
        self.rect(((self.width - 6.) * f).round(), top - 4., 6., 11., MINT);
        self.text(
            v,
            28.,
            top + 20.,
            16.,
            if p.paused {
                "SPACE   再生"
            } else {
                "SPACE   一時停止"
            },
        );
        self.value(
            v,
            28.,
            top + 49.,
            14.,
            format_args!("{:03} / {:03}     60 Hz", lab.tick, lab.duration()),
        );
        self.value(
            v,
            203.,
            top + 21.,
            15.,
            format_args!("S    {}x", SPEED[p.speed]),
        );
        self.text(v, 203., top + 49., 14., "←  →   コマ送り");
        let names = match lab.mode {
            Mode::Human => ["待機", "歩行", "走行"],
            Mode::Quadruped => ["観察", "歩行", "疾走"],
            Mode::Target => ["石碑に触れる", "踏み込み", "旋回"],
        };
        for (i, name) in names.into_iter().enumerate() {
            let x = self.width * 0.5 - 213. + i as f32 * 144.;
            self.rect(
                x,
                top + 23.,
                136.,
                42.,
                if i == lab.index { BLUE } else { DIM },
            );
            self.value(
                v,
                x + 14.,
                top + 34.,
                15.,
                format_args!("{}    {name}", i + 1),
            );
        }
        let action = match lab.mode {
            Mode::Target if lab.index == 2 => "C   補正を中断",
            Mode::Target if lab.wall => "W   壁を外す      C   中断",
            Mode::Target => "W   壁を置く      C   中断",
            _ if lab.plant => "F   接地補正 ON",
            _ => "F   接地補正 OFF",
        };
        self.text(v, self.width - 310., top + 21., 15., action);
        self.text(
            v,
            self.width - 310.,
            top + 49.,
            14.,
            "R   先頭へ      HOME   視点を戻す      ESC   終了",
        );
        frame.draw_overlay(&self.layers)?;
        Ok(())
    }
}
