//! Small, fixed atlas for the Japanese captions and the controls.
use super::*;
use crate::{
    combat::{DRAW_TIME, Hit, Kind, WARRIOR_HP},
    game::HEARTS,
};
use sashiko_renderer_pbr::{
    canvas::{Layer, Paint},
    core::{
        graph::{ImageDesc, ImageView, RasterRect},
        runtime::ManagedImage,
    },
    pipeline::AssetPreparation,
};
use std::collections::{BTreeMap, BTreeSet};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
};

const SIDE: usize = 24;
const CELL: usize = 56;
const EM: f32 = 38.;
const INK: [f32; 4] = [0.004, 0.015, 0.033, 0.81];
const BORDER: [f32; 4] = [0.89, 0.70, 0.35, 0.92];
const PEARL: [f32; 4] = [0.96, 0.93, 0.78, 1.];
const BLUE: [f32; 4] = [0.28, 0.89, 1., 1.];
const CORD: [f32; 4] = [0.91, 0.092, 0.018, 1.];

pub(super) struct Hud {
    glyphs: BTreeMap<char, (usize, f32)>,
    atlas: ManagedImage,
    layers: Vec<Layer>,
}

impl Hud {
    pub fn new(renderer: &mut WindowRenderer) -> Result<Self> {
        let bytes = include_bytes!("../../../../crates/sashiko-ui/fonts/NotoSansJP-Regular.otf");
        let font = FontRef::from_index(bytes, 0).ok_or("invalid HUD font")?;
        let mut cache = ScaleContext::new();
        let mut face = cache.builder(font).size(EM).build();
        let metrics = font.glyph_metrics(&[]).scale(EM);
        let chars: BTreeSet<char> = (' '..='~')
            .chain(include_str!("hud.rs").chars().filter(|c| !c.is_ascii()))
            .collect();
        let size = SIDE * CELL;
        if chars.len() > SIDE * SIDE {
            return Err("caption atlas exhausted".into());
        }
        let mut glyphs = BTreeMap::new();
        let mut map = vec![0; size * size * 4];
        for (slot, ch) in chars.into_iter().enumerate() {
            let id = font.charmap().map(ch);
            glyphs.insert(ch, (slot, metrics.advance_width(id)));
            if ch.is_whitespace() {
                continue;
            }
            if id == 0 {
                return Err(format!("missing glyph {ch}").into());
            }
            let image = Render::new(&[Source::Outline])
                .render(&mut face, id)
                .ok_or("could not rasterize caption")?;
            let p = image.placement;
            let x = usize::try_from(8 + p.left)?;
            let y = usize::try_from(42 - p.top)?;
            if x + p.width as usize > CELL || y + p.height as usize > CELL {
                return Err("glyph exceeds its cell".into());
            }
            for (i, a) in image.data.into_iter().enumerate() {
                let row = slot / SIDE * CELL + y + i / p.width as usize;
                let col = slot % SIDE * CELL + x + i % p.width as usize;
                let offset = (row * size + col) * 4;
                map[offset..offset + 4].copy_from_slice(&[a, a, (a as f32 * 0.87) as u8, a]);
            }
        }
        let desc = ImageDesc::rgba8(size as u32, size as u32);
        let group = "hart captions";
        renderer.check_texture_support(desc, true)?;
        if renderer
            .replace_asset_reservations(group, &[], &[desc], &[Default::default()])?
            .is_pending()
        {
            return Err("HUD upload requires an idle renderer".into());
        }
        let (ticket, atlas) = renderer.upload_texture_mips(group, desc, 0..1, &map)?;
        let start = Instant::now();
        while !renderer.poll_texture_upload(ticket)? {
            if start.elapsed() > Duration::from_secs(30) {
                return Err("caption upload timeout".into());
            }
            std::thread::yield_now();
        }
        Ok(Self {
            glyphs,
            atlas,
            layers: Vec::with_capacity(384),
        })
    }

    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, [r, g, b, a]: [f32; 4]) {
        if w == 0 || h == 0 {
            return;
        }
        self.layers.push(Layer {
            paint: Paint::Color([r * a, g * a, b * a, a]),
            rect: RasterRect::new(x, y, w, h),
            clip: None,
        });
    }

    fn width(&self, em: f32, s: &str) -> u32 {
        s.chars()
            .map(|c| self.glyphs[&c].1 * em / EM)
            .sum::<f32>()
            .ceil() as u32
    }

    fn text(&mut self, v: ImageView, x: u32, y: u32, em: f32, s: &str) {
        let k = em / EM;
        let cell = CELL as f32 * k;
        let mut left = x as f32 - 8. * k;
        let top = (y as f32 - 9. * k).round();
        for ch in s.chars() {
            let (slot, width) = self.glyphs[&ch];
            if !ch.is_whitespace() {
                self.layers.push(Layer {
                    paint: Paint::MappedImage {
                        view: v,
                        origin: [
                            left.round() - (slot % SIDE) as f32 * cell,
                            top - (slot / SIDE) as f32 * cell,
                        ],
                        size: [cell * SIDE as f32; 2],
                    },
                    rect: RasterRect::new(
                        left.round() as u32,
                        top as u32,
                        cell.ceil() as u32,
                        cell.ceil() as u32,
                    ),
                    clip: None,
                });
            }
            left += width * k;
        }
    }

    fn banner(&mut self, v: ImageView, top: u32, em: f32, text: &str) {
        let width = self.width(em, text);
        let x = (SIZE[0] - width) / 2;
        self.rect(x - 22, top - 10, width + 44, em as u32 + 23, INK);
        self.rect(x - 22, top - 10, 3, em as u32 + 23, BORDER);
        self.text(v, x, top, em, text);
    }

    fn aim(&mut self, g: &Game) {
        if g.hunter.draw == 0 && g.hunter.release == 0 && (!g.focus || g.target().is_none()) {
            return;
        }
        let charge = g.hunter.draw as f32 / DRAW_TIME as f32;
        let gap = 6 + ((1. - charge) * 8.) as u32;
        let color = if g.hunter.draw == DRAW_TIME {
            BLUE
        } else {
            PEARL
        };
        let (x, y) = (SIZE[0] / 2, SIZE[1] / 2);
        for (i, j, w, h) in [
            (x - gap - 7, y - 1, 7, 2),
            (x + gap, y - 1, 7, 2),
            (x - 1, y - gap - 7, 2, 7),
            (x - 1, y + gap, 2, 7),
            (x - 2, y - 2, 4, 4),
        ] {
            self.rect(i - 1, j - 1, w + 2, h + 2, INK);
            self.rect(i, j, w, h, color);
        }
        if g.hunter.draw > 0 {
            self.rect(x - 25, y + 26, 50, 5, INK);
            self.rect(x - 24, y + 27, (48. * charge) as u32, 3, color);
        }
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, g: &Game, paused: bool) -> Result<()> {
        self.layers.clear();
        let key = frame
            .graph()
            .import_image("hart type", self.atlas.snapshot())?;
        let v = frame.graph().image_view(key, 0, 0)?;
        let (title, goal, story) = chapter(g);
        let width = self.width(16., goal).max(self.width(22., title)) + 48;
        self.rect(30, 27, width, 78, INK);
        self.rect(30, 27, 4, 78, CORD);
        self.rect(34, 27, 38, 2, BORDER);
        self.text(v, 52, 38, 22., title);
        self.text(v, 52, 73, 16., goal);
        if g.chapter != Chapter::Rain {
            self.rect(1094, 28, 154, 38, INK);
            for i in 0..HEARTS {
                let x = 1110 + u32::from(i) * 26;
                self.rect(
                    x,
                    45,
                    18,
                    5,
                    if g.hunter.hp > i {
                        CORD
                    } else {
                        [0.19, 0.19, 0.2, 1.]
                    },
                );
            }
        }
        if let Some(e) = g.target().filter(|e| e.kind != Kind::Straw) {
            let name = match e.kind {
                Kind::Hound => "山犬",
                Kind::Mud => "泥人形",
                Kind::Warrior => "落武者",
                Kind::Hart => "神鹿の穢れ",
                _ => unreachable!(),
            };
            self.rect(1094, 69, 154, 57, INK);
            self.text(v, 1110, 77, 16., name);
            for i in 0..e.hp {
                self.rect(
                    1110 + u32::from(i) * 26,
                    107,
                    18,
                    5,
                    if e.kind == Kind::Hart { BLUE } else { BORDER },
                );
            }
        }
        self.aim(g);
        if paused || g.hunter.hp == 0 {
            self.rect(0, 0, 1280, 720, [0.003, 0.009, 0.017, 0.60]);
            if paused {
                self.banner(v, 287, 30., "雨を曳く鹿");
                self.banner(
                    v,
                    368,
                    19.,
                    if g.chapter == Chapter::Rain {
                        "P  再開      H  表示切替      Esc  終了"
                    } else {
                        "P  再開      R  やり直し      H  表示切替      Esc  終了"
                    },
                );
            } else {
                self.banner(v, 292, 28., "山道に倒れた");
                self.banner(v, 362, 18., "R  直前の道から再開");
            }
        } else {
            if g.hunter.hurt > 63 {
                for x in [0, 1268] {
                    self.rect(x, 0, 12, 720, CORD);
                }
            }
            if let Some(line) = caption(g, story) {
                self.banner(v, 579, 20., line);
            }
            let keys = if g.chapter == Chapter::Rain {
                "WASD  歩く     Shift  走る     F  里へ向く     H  表示切替     Esc  終了"
            } else {
                "WASD  移動     Shift  走る     F  注目     J  弓を引いて放す     K  太刀     Space  回避     P  休む"
            };
            self.banner(v, 657, 15., keys);
        }
        frame.draw_overlay(&self.layers)?;
        Ok(())
    }
}

fn chapter(g: &Game) -> (&'static str, &'static str, &'static str) {
    match g.chapter {
        Chapter::Fields => (
            "一　日照りの里",
            "道なりに進み、巻藁の的を射る",
            "雨はもう、ひと月も降っていない。",
        ),
        Chapter::Hounds => (
            "二　水の蹄跡",
            "水の溜まる蹄跡を追い、山犬を退ける",
            "土は乾ききっているのに、蹄の跡にだけ水がある。",
        ),
        Chapter::Mud => (
            "三　里と山の境",
            "草原を抜け、木橋の泥人形を祓う",
            "草の向こうから、川音に交じって雨音がする。",
        ),
        Chapter::Crossing => (
            "三　里と山の境",
            "木橋の真ん中に残る水の跡を踏む",
            "橋板に新しい滴が落ちている。",
        ),
        Chapter::Warrior => (
            "四　父の面影",
            "対岸の林道を上り、落武者を鎮める",
            "この橋を渡ると、父上はいつも足を速めた。",
        ),
        Chapter::Chase => (
            "五　鹿一頭ぶんの雨",
            "白い神鹿を追って木橋まで引き返す",
            "晴れた山を、鹿一頭ぶんの雨が横切った。",
        ),
        Chapter::Hart => (
            "六　穢れた角",
            "草原で突進をかわし、角の黒い矢を祓う",
            "角に絡む黒い矢にも、父上の紋がある。",
        ),
        Chapter::Rain => (
            "終　雨を曳く鹿",
            "雨の里山を自由に歩けます",
            "今度は、私の頬にも雨が落ちた。",
        ),
    }
}

fn caption(g: &Game, story: &'static str) -> Option<&'static str> {
    if g.chapter == Chapter::Rain {
        return (g.elapsed < 330).then_some(story);
    }
    if let Some(e) = g.target() {
        if e.motion == Motion::Windup && e.kind != Kind::Warrior {
            return Some("足を止めた。横に動いて Space でかわす");
        }
        if e.kind == Kind::Hart && e.motion == Motion::Recover {
            return Some("今だ。F で角の赤い結び目を狙い、矢を放つ");
        }
        if e.kind == Kind::Warrior {
            if matches!(e.motion, Motion::Windup | Motion::Charge | Motion::Recover) {
                return Some("太刀を振り上げた時と、振り下ろした直後が隙だ");
            }
            let sight = (e.body() - g.view.eye).normalize_or_zero();
            if e.motion == Motion::Approach
                && e.hp == WARRIOR_HP
                && g.feedback.is_none()
                && g.view.axes()[2].dot(sight) > 0.9
            {
                return Some("あの鎧の紋。父上のものだ。");
            }
        }
        if e.kind == Kind::Straw {
            return Some("F を押したまま J で弓を引く。狙いが定まったら J を離す");
        }
    }
    if let Some((hit, _, _)) = g.feedback {
        return Some(match hit {
            Hit::Cleanse => "黒い矢が一本、雨に溶けた。",
            Hit::Body => "胴を射ても穢れは祓えない。角を狙おう。",
            Hit::Sealed => "鹿が頭を上げるまで待とう。",
            Hit::Guard => "刃に弾かれた。攻撃の隙を狙おう。",
            Hit::Wound => return None,
        });
    }
    if g.elapsed < 222 {
        Some(story)
    } else if g.hunter.feet.distance_squared(g.trail.marks[g.near].feet) > 49. {
        Some("F を押したまま W で蹄の跡へ戻る")
    } else {
        None
    }
}

#[cfg(test)]
#[test]
fn the_hunter_recognizes_the_crest_only_when_facing_the_warrior() {
    use crate::{combat::Enemy, rehearsal::CLEAR};
    let mut game = Game::new(&CLEAR).unwrap();
    game.chapter = Chapter::Warrior;
    let story = chapter(&game).2;
    let mut foe = Enemy::new(Kind::Warrior, game.trail.destination(game.chapter), 0.);
    game.foes[0] = foe;
    assert_eq!(caption(&game, story), Some(story));
    foe.feet = game.hunter.feet + game.view.axes()[2] * 12.;
    foe.motion = Motion::Approach;
    game.foes[0] = foe;
    assert_eq!(caption(&game, story), Some("あの鎧の紋。父上のものだ。"));
    game.view.yaw += std::f32::consts::PI;
    assert_eq!(caption(&game, story), Some(story));
}
