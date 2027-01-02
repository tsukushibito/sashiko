use super::{Player, Result, Scene};
use sashiko_renderer_pbr::{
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

fn tab_start(width: f32, index: usize) -> f32 {
    width * 0.5 - 280. + index as f32 * 140.
}

fn scale([w, h]: [u32; 2]) -> Option<f32> {
    (w >= 320 && h >= 180).then(|| (h as f32 / 720.).min(w as f32 / 1280.))
}

pub(super) enum Click {
    Tab(Scene),
    World,
    Ignore,
}
pub(super) fn hit(size: [u32; 2], [x, y]: [f64; 2]) -> Click {
    let Some(s) = scale(size) else {
        return Click::World;
    };
    let x = x as f32 / s;
    let y = y as f32 / s;
    if (14.0..56.0).contains(&y) {
        for (i, scene) in crate::lab::SCENES.into_iter().enumerate() {
            let offset = x - tab_start(size[0] as f32 / s, i);
            if (0.0..130.0).contains(&offset) {
                return Click::Tab(scene);
            }
        }
    }
    if y < 70. || y >= size[1] as f32 / s - 100. {
        Click::Ignore
    } else {
        Click::World
    }
}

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
    pub fn load(path: &std::path::Path) -> Result<(Self, (ImageDesc, Vec<u8>))> {
        let bytes = std::fs::read(path)?;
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
                (((x + w) * s).round() - (x * s).round()).max(1.) as u32,
                (((y + h) * s).round() - (y * s).round()).max(1.) as u32,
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
        p: &Player,
    ) -> Result<()> {
        let [w, h] = frame.scene_view().extent;
        let Some(s) = scale([w, h]) else {
            return Ok(());
        };
        self.unit = s;
        self.width = w as f32 / self.unit;
        self.height = h as f32 / self.unit;
        self.layers.clear();
        let token = frame.graph().import_image("physics lab type", atlas)?;
        let v = frame.graph().image_view(token, 0, 0)?;
        let lab = &p.lab;
        self.rect(0., 0., self.width, 70., INK);
        for (x, y, color) in [
            (28., 23., MINT),
            (41., 23., GOLD),
            (28., 36., MINT),
            (41., 36., MINT),
        ] {
            self.rect(x, y, 10., 10., color);
        }
        self.text(v, 66., 21., 20., "SASHIKO   /   Physics Lab");
        for (i, (scene, label)) in [
            (Scene::Stack, "1    積み箱"),
            (Scene::Domino, "2    ドミノ"),
            (Scene::Rain, "3    一斉落下"),
            (Scene::Cloth, "4    布"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = tab_start(self.width, i);
            if scene == lab.scene {
                self.rect(x, 14., 130., 42., BLUE);
                self.rect(x, 54., 130., 2., MINT);
            }
            self.text(v, x + 16., 23., 16., label);
        }
        let state = if p.paused {
            "一時停止"
        } else if p.slow {
            "再生中    ×0.25"
        } else {
            "再生中    ×1.0"
        };
        self.rect(
            self.width - 176.,
            31.,
            8.,
            8.,
            if p.paused { GOLD } else { MINT },
        );
        self.text(v, self.width - 155., 23., 16., state);
        let y = self.height - 100.;
        self.rect(0., y, self.width, 100., INK);
        if lab.scene == Scene::Cloth {
            let action = lab.cloth.action;
            self.text(
                v,
                28.,
                y + 14.,
                18.,
                if action.motion == crate::cloth::Motion::Stance {
                    "目標面              裾   制限なし              裾   背面制限と長さ追従"
                } else {
                    "袖   12 骨                袖   182 点                裾   160 点"
                },
            );
            self.value(
                v,
                560.,
                y + 14.,
                18.,
                format_args!("{:?}     {}  tick    /    60 Hz", action.motion, lab.tick()),
            );
            self.value(
                v,
                self.width - 342.,
                y + 14.,
                17.,
                format_args!(
                    "W   風   {} m/s      G   突風   {}",
                    action.wind,
                    if action.gusts { "ON" } else { "OFF" }
                ),
            );
            self.rect(28., y + 52., self.width - 56., 1., DIM);
            self.text(v,28.,y+66.,15.,"L   上げ下げ       F   振る       B   肘を曲げる       D   急停止       T   反転       P   転送       A   開脚       SPACE   再生・停止       →   コマ送り       R   リセット");
            frame.draw_overlay(&self.layers)?;
            return Ok(());
        }
        self.value(
            v,
            28.,
            y + 14.,
            18.,
            format_args!("動作中   {} / {}  体", lab.awake()?, lab.pieces().len()),
        );
        self.value(
            v,
            284.,
            y + 14.,
            18.,
            format_args!("接触開始   {}  回", lab.impacts),
        );
        self.value(
            v,
            560.,
            y + 14.,
            18.,
            format_args!("{}  tick    /    60 Hz", lab.world.tick()),
        );
        self.text(
            v,
            self.width - 342.,
            y + 14.,
            17.,
            "左クリックで押す     右ドラッグで回転",
        );
        self.rect(28., y + 52., self.width - 56., 1., DIM);
        self.text(
            v,
            28.,
            y + 66.,
            15.,
            "SPACE   再生・停止       →   コマ送り       S   スロー       R   リセット",
        );
        self.text(
            v,
            self.width - 466.,
            y + 66.,
            15.,
            "↑↓   ズーム        HOME   視点を戻す        ESC   終了",
        );
        frame.draw_overlay(&self.layers)?;
        Ok(())
    }
}
