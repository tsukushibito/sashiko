//! Fixed source-pixel annotations. Only a deliberate ground correction can
//! see through a foreground object. The label and terrain plane are independent.
use crate::{Digest, Image, Result, Viewpoint, invalid};
use glam::{DMat4, DVec3, DVec4};
use sashiko::asset::world::{Grid, Placement};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    #[default]
    Pin,
    Path,
    Brush,
    Erase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Auto,
    Image,
    Manual,
    Terrain,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    #[serde(rename = "type")]
    pub tool: Tool,
    pub points: Vec<[u32; 2]>,
    #[serde(default = "radius")]
    pub radius: u32,
}
fn radius() -> u32 {
    10
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub frame: String,
    pub text: String,
    pub strokes: Vec<Mark>,
    pub mode: Mode,
    pub placement: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Target {
    #[serde(flatten)]
    pub subject: Subject,
    pub uncertain: bool,
    pub visible_share: f64,
    pub manual_candidates: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Subject {
    Terrain {
        center: [f64; 3],
        min: [f64; 3],
        max: [f64; 3],
        step_m: u16,
        grid_spans: Vec<[i32; 3]>,
        pixels: usize,
    },
    Manual {
        placement: Placement,
    },
    Image {
        reason: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Metadata {
    pub format: u32,
    pub revision: Digest,
    pub viewpoint: Viewpoint,
    pub backend: String,
    pub after: bool,
    pub viewport: [u32; 4],
    pub focus_cell: [i32; 2],
    pub exposure_ev: f32,
    pub clip_from_world: [[f64; 4]; 4],
    pub grid: Grid,
    pub placements: Vec<Placement>,
}

pub struct Frame {
    pub info: Metadata,
    pub image: Image,
    pub hashes: BTreeMap<String, Digest>,
    labels: Vec<u16>,
    depths: Vec<f32>,
    inverse: DMat4,
}
pub struct Annotation {
    pub target: Target,
    /// Straight-alpha overlay, identical for the on-screen and saved result.
    pub overlay: Image,
}

impl Annotation {
    pub fn composite(&self, base: &Image) -> Result<Image> {
        if self.overlay.size != base.size {
            return Err(invalid("different annotation extent"));
        }
        let mut out = base.clone();
        for (dst, src) in out
            .rgba
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.overlay.rgba.as_chunks::<4>().0)
        {
            let t = u16::from(src[3]);
            for i in 0..3 {
                dst[i] =
                    ((u16::from(dst[i]) * (255 - t) + u16::from(src[i]) * t + 127) / 255) as u8;
            }
        }
        Ok(out)
    }
}

/// Round caps and round joins for a path in the source image.
fn segment([w, h]: [u32; 2], a: [u32; 2], b: [u32; 2], radius: u32, mut pixel: impl FnMut(usize)) {
    let [ax, ay] = a.map(i64::from);
    let [bx, by] = b.map(i64::from);
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let r = i64::from(radius);
    for y in (ay.min(by) - r).max(0)..=(ay.max(by) + r).min(i64::from(h) - 1) {
        // Only visit a band around the part of the segment near this row.
        let (left, right) = if dy == 0 {
            (ax.min(bx) - r, ax.max(bx) + r)
        } else {
            let x = |v: i64| ax + dx * (v - ay).clamp(dy.min(0), dy.max(0)) / dy;
            (
                x(y - r).min(x(y + r)) - r - 1,
                x(y - r).max(x(y + r)) + r + 1,
            )
        };
        for x in left.max(0)..=right.min(i64::from(w) - 1) {
            let (u, v) = (x - ax, y - ay);
            let t = u * dx + v * dy;
            let hit = if t <= 0 {
                u * u + v * v <= r * r
            } else if t >= l2 {
                (x - bx).pow(2) + (y - by).pow(2) <= r * r
            } else {
                (u * dy - v * dx).pow(2) <= r * r * l2
            };
            if hit {
                pixel(y as usize * w as usize + x as usize);
            }
        }
    }
}

pub fn paint(mask: &mut [u8], size: [u32; 2], stroke: &Mark) -> Result<()> {
    let [w, h] = size;
    let &end = stroke
        .points
        .last()
        .ok_or_else(|| invalid("empty stroke"))?;
    if w > 8192
        || h > 8192
        || (w * h) as usize != mask.len()
        || !(1..=256).contains(&stroke.radius)
        || stroke.points.iter().any(|&[x, y]| x >= w || y >= h)
    {
        return Err(invalid("stroke outside frame or invalid brush radius"));
    }
    if stroke.tool == Tool::Pin {
        mask[(end[1] * w + end[0]) as usize] = 1;
        return Ok(());
    }
    let radius = if stroke.tool == Tool::Path {
        2
    } else {
        stroke.radius
    };
    let value = u8::from(stroke.tool != Tool::Erase);
    let mut prev = stroke.points[0];
    for &p in &stroke.points {
        segment(size, prev, p, radius, |i| mask[i] = value);
        prev = p;
    }
    Ok(())
}

impl Frame {
    pub fn open(path: &Path, revision: Digest) -> Result<Self> {
        let mut hashes = BTreeMap::new();
        let mut read = |name: &str| -> Result<Vec<u8>> {
            let bytes = fs::read(path.join(name))?;
            hashes.insert(name.to_owned(), Digest::of(&bytes));
            Ok(bytes)
        };
        let info: Metadata = serde_json::from_slice(&read("frame.json")?)?;
        info.viewpoint.validate().map_err(invalid)?;
        let [w, h] = info.viewpoint.extent;
        if info.format != 1
            || info.revision != revision
            || info.viewport != [0, 0, w, h]
            || info.grid.step_m == 0
            || info
                .placements
                .iter()
                .map(|p| &p.id)
                .collect::<BTreeSet<_>>()
                .len()
                != info.placements.len()
            || !matches!(info.backend.as_str(), "d3d12" | "vulkan")
        {
            return Err(invalid("unexpected capture metadata"));
        }
        let inverse = DMat4::from_cols_array_2d(&info.clip_from_world).inverse();
        if !inverse.is_finite() {
            return Err(invalid("singular projection"));
        }
        let image = Image::decode(&read("color.png")?)?;
        let n = (w * h) as usize;
        let bytes = read("selection.bin")?;
        if image.size != [w, h] || bytes.len() != 6 * n {
            return Err(invalid("capture size mismatch"));
        }
        let mut labels = Vec::with_capacity(n);
        let mut depths = Vec::with_capacity(n);
        for &[a, b, c, d, e, f] in bytes.as_chunks::<6>().0 {
            let label = u16::from_le_bytes([a, b]);
            let z = f32::from_le_bytes([c, d, e, f]);
            if usize::from(label) >= 3 + info.placements.len() || !(0.0..=1.0).contains(&z) {
                return Err(invalid("invalid selection map"));
            }
            labels.push(label);
            depths.push(z);
        }
        Ok(Self {
            info,
            image,
            hashes,
            labels,
            depths,
            inverse,
        })
    }

    fn terrain(&self, selected: &[bool]) -> Result<Subject> {
        let [w, h] = self.image.size;
        let step_m = self.info.grid.step_m;
        let mut samples = BTreeSet::new();
        let mut sum = DVec3::ZERO;
        let mut min = DVec3::splat(f64::INFINITY);
        let mut max = -min;
        let mut pixels = 0usize;
        for (i, _) in selected.iter().enumerate().filter(|(_, v)| **v) {
            let u = (i as u32 % w) as f64 + 0.5;
            let v = (i as u32 / w) as f64 + 0.5;
            let p = self.inverse
                * DVec4::new(
                    2. * u / w as f64 - 1.,
                    2. * v / h as f64 - 1.,
                    self.depths[i] as f64,
                    1.,
                );
            let p = p.truncate() / p.w;
            if !p.is_finite() {
                return Err(invalid("invalid capture projection"));
            }
            sum += p;
            min = min.min(p);
            max = max.max(p);
            pixels += 1;
            samples.insert([p.z, p.x].map(|a| (a / f64::from(step_m)).round_ties_even() as i32));
        }
        if pixels == 0 {
            return Err(invalid(
                "選択範囲に詳細地形がありません。近づくか「画像のみ」を選んでください。",
            ));
        }
        let mut grid_spans: Vec<[i32; 3]> = Vec::new();
        for [z, x] in samples {
            if let Some(last) = grid_spans.last_mut()
                && last[0] == z
                && last[2].checked_add(1) == Some(x)
            {
                last[2] = x;
            } else {
                grid_spans.push([z, x, x]);
            }
        }
        let rounded = |p: DVec3| (p * 1000.).round().to_array().map(|v| v / 1000.);
        Ok(Subject::Terrain {
            center: rounded(sum / pixels as f64),
            min: rounded(min),
            max: rounded(max),
            step_m,
            grid_spans,
            pixels,
        })
    }

    pub fn visible(&self) -> impl Iterator<Item = &Placement> {
        self.info
            .placements
            .iter()
            .enumerate()
            .filter_map(|(i, p)| self.labels.contains(&((i + 3) as u16)).then_some(p))
    }

    pub fn select(&self, note: &Note, masked_kinds: &[&str]) -> Result<Annotation> {
        let mut mask = vec![0; self.labels.len()];
        for mark in &note.strokes {
            paint(&mut mask, self.image.size, mark)?;
        }
        let mut counts = BTreeMap::new();
        let mut total = 0;
        for (&m, &k) in mask.iter().zip(&self.labels) {
            if m != 0 {
                *counts.entry(k).or_insert(0usize) += 1;
                total += 1;
            }
        }
        let mut ranked: Vec<_> = counts.into_iter().collect();
        ranked.sort_by_key(|p| std::cmp::Reverse(p.1));
        let &(winner, count) = ranked
            .first()
            .ok_or_else(|| invalid("ピン、経路、または範囲を描いてください。"))?;
        let visible_share = count as f64 / total as f64;
        let item = |k: u16| &self.info.placements[usize::from(k) - 3];
        let uncertain = note.mode == Mode::Auto
            && (visible_share < 0.75
                || winner == 2
                || (winner >= 3 && masked_kinds.contains(&item(winner).kind.as_str())));
        let key = match note.mode {
            Mode::Auto => winner,
            Mode::Image => 0,
            Mode::Terrain => 1,
            Mode::Manual => {
                let id = note
                    .placement
                    .as_deref()
                    .ok_or_else(|| invalid("手置きの ID を指定してください"))?;
                self.info
                    .placements
                    .iter()
                    .position(|p| p.id == id)
                    .and_then(|n| u16::try_from(n + 3).ok())
                    .filter(|k| self.labels.contains(k))
                    .ok_or_else(|| invalid("画面にある手置きの ID を指定してください"))?
            }
        };
        let selected: Vec<_> = self
            .labels
            .iter()
            .enumerate()
            .map(|(i, &k)| match key {
                1 => mask[i] != 0 && self.depths[i] < 1. && (note.mode == Mode::Terrain || k == 1),
                0 | 2 => mask[i] != 0,
                _ => k == key,
            })
            .collect();
        let subject = match key {
            1 => self.terrain(&selected)?,
            0 | 2 => Subject::Image {
                reason: if key == 2 {
                    "read_only_or_distant"
                } else if note.mode == Mode::Image {
                    "image"
                } else {
                    "sky"
                }
                .into(),
            },
            _ => Subject::Manual {
                placement: item(key).clone(),
            },
        };
        let manual_candidates = ranked
            .iter()
            .filter(|p| p.0 >= 3)
            .map(|p| item(p.0).id.clone())
            .collect();
        let target = Target {
            subject,
            uncertain,
            visible_share,
            manual_candidates,
        };
        let overlay = overlay(self.image.size, &mask, &selected, &note.strokes);
        Ok(Annotation { target, overlay })
    }
}

fn overlay(size: [u32; 2], mask: &[u8], selected: &[bool], strokes: &[Mark]) -> Image {
    let [w, h] = size;
    let mut rgba = vec![0; mask.len() * 4];
    let mut set = |i: usize, color: [u8; 4]| rgba[i * 4..i * 4 + 4].copy_from_slice(&color);
    for (i, &on) in selected.iter().enumerate() {
        if !on {
            if mask[i] != 0 {
                set(i, [252, 135, 58, 143]);
            }
            continue;
        }
        let [x, y] = [i as u32 % w, i as u32 / w];
        let edge = (x >= 2 && !selected[i - 2])
            || (x + 2 < w && !selected[i + 2])
            || (y >= 2 && !selected[i - 2 * w as usize])
            || (y + 2 < h && !selected[i + 2 * w as usize]);
        set(
            i,
            if edge {
                [104, 255, 225, 255]
            } else if mask[i] != 0 {
                [252, 144, 66, 131]
            } else {
                [87, 235, 209, 78]
            },
        );
    }
    for stroke in strokes {
        let &[x, y] = stroke.points.last().unwrap();
        if mask[(y * w + x) as usize] == 0 {
            continue;
        }
        if stroke.tool == Tool::Pin {
            for radius in [12, 10, 8, 6, 2] {
                let color = match radius {
                    12 | 8 => [10, 24, 41, 255],
                    10 => [255, 192, 75, 255],
                    6 => [24, 34, 41, 90],
                    _ => [255; 4],
                };
                segment(size, [x, y], [x, y], radius, |i| set(i, color));
            }
        } else if stroke.tool == Tool::Path && stroke.points.len() > 1 {
            let [a, b] = stroke.points[stroke.points.len() - 2];
            let angle = (y as f32 - b as f32).atan2(x as f32 - a as f32);
            for t in [angle - 0.52, angle + 0.52] {
                let end = [
                    (x as f32 - 14. * t.cos()) as u32,
                    (y as f32 - 14. * t.sin()) as u32,
                ];
                segment(size, [x, y], end, 2, |i| set(i, [255, 192, 75, 255]));
            }
        }
    }
    Image { size, rgba }
}
