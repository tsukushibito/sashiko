//! Fixed source-pixel annotations. Only a deliberate ground correction can
//! see through a foreground object. The label and terrain plane are independent.
use crate::landscape::{Instance, Location};
use crate::{Digest, Image, Result, Viewpoint, invalid};
use sashiko::asset::world::{Grid, Placement};
use sashiko::authoring::review::CaptureProjection;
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
    Generated,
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
    /// Kept separately from the area mask. Disconnected and erased pieces
    /// are never silently connected through sky or another selected object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<Vec<[f64; 3]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    pub uncertain: bool,
    pub visible_share: f64,
    pub manual_candidates: Vec<String>,
    #[serde(default)]
    pub generated_candidates: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landscape: Option<Location>,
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
    Generated {
        instance: Instance,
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
    #[serde(default)]
    pub generated: Vec<Instance>,
}

pub struct Frame {
    pub info: Metadata,
    pub image: Image,
    pub hashes: BTreeMap<String, Digest>,
    labels: Vec<u16>,
    depths: Vec<f32>,
    projection: CaptureProjection,
    visible: BTreeSet<u16>,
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
            || info.generated.len() + info.placements.len() > 65533
            || info
                .generated
                .iter()
                .map(|g| g.id.as_str())
                .collect::<BTreeSet<_>>()
                .len()
                != info.generated.len()
            || info.generated.iter().any(|g| !g.valid(&info.grid))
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
        let projection = CaptureProjection::new(info.clip_from_world, [w, h])
            .ok_or_else(|| invalid("singular projection"))?;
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
            if usize::from(label) >= 3 + info.placements.len() + info.generated.len()
                || !(0.0..=1.0).contains(&z)
            {
                return Err(invalid("invalid selection map"));
            }
            labels.push(label);
            depths.push(z);
        }
        Ok(Self {
            visible: labels.iter().copied().filter(|k| *k >= 3).collect(),
            info,
            image,
            hashes,
            labels,
            depths,
            projection,
        })
    }

    fn terrain(&self, selected: &[bool]) -> Result<Subject> {
        let w = self.image.size[0];
        let step_m = self.info.grid.step_m;
        let mut samples = BTreeSet::new();
        let mut sum = [0.; 3];
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let mut pixels = 0usize;
        for (i, _) in selected.iter().enumerate().filter(|(_, v)| **v) {
            let p = self
                .projection
                .world_at([i as u32 % w, i as u32 / w], self.depths[i])
                .ok_or_else(|| invalid("invalid capture projection"))?;
            for axis in 0..3 {
                sum[axis] += p[axis];
                min[axis] = min[axis].min(p[axis]);
                max[axis] = max[axis].max(p[axis]);
            }
            pixels += 1;
            samples.insert([p[2], p[0]].map(|a| (a / f64::from(step_m)).round_ties_even() as i32));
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
        let rounded = |p: [f64; 3]| p.map(|v| (v * 1000.).round() / 1000.);
        Ok(Subject::Terrain {
            center: rounded(sum.map(|v| v / pixels as f64)),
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
            .filter_map(|(i, p)| self.visible.contains(&((i + 3) as u16)).then_some(p))
    }

    pub fn visible_generated(&self) -> impl Iterator<Item = &Instance> {
        let start = self.info.placements.len() + 3;
        self.info
            .generated
            .iter()
            .enumerate()
            .filter_map(move |(i, g)| self.visible.contains(&((i + start) as u16)).then_some(g))
    }

    pub fn ground(&self, [x, y]: [u32; 2]) -> Option<[f64; 3]> {
        let [w, h] = self.image.size;
        if x >= w || y >= h {
            return None;
        }
        let z = self.depths[(y * w + x) as usize];
        if z >= 1. {
            return None;
        }
        self.projection.world_at([x, y], z)
    }

    fn path_pieces(&self, note: &Note, selected: &[bool]) -> Vec<Vec<[f64; 3]>> {
        let mut paths = Vec::new();
        for stroke in note.strokes.iter().filter(|s| s.tool == Tool::Path) {
            let mut piece = Vec::new();
            let mut previous = None;
            for pair in stroke.points.windows(2) {
                let [a, b] = [pair[0], pair[1]];
                let n = a[0].abs_diff(b[0]).max(a[1].abs_diff(b[1])).max(1);
                for j in 0..=n {
                    let p = std::array::from_fn(|k| {
                        ((f64::from(a[k]) * f64::from(n - j) + f64::from(b[k]) * f64::from(j))
                            / f64::from(n))
                        .round() as u32
                    });
                    if previous == Some(p) {
                        continue;
                    }
                    previous = Some(p);
                    if selected[(p[1] * self.image.size[0] + p[0]) as usize]
                        && let Some(world) = self.ground(p)
                    {
                        piece.push(world);
                    } else if !piece.is_empty() {
                        paths.push(std::mem::take(&mut piece));
                    }
                }
            }
            if !piece.is_empty() {
                paths.push(piece);
            }
        }
        paths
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
        let start = self.info.placements.len() + 3;
        let generated = |k: u16| &self.info.generated[usize::from(k) - start];
        let auto_asset = match winner {
            0..=2 => None,
            k if usize::from(k) < start => Some(item(k).kind.as_str()),
            k => Some(generated(k).asset.as_str()),
        };
        let uncertain = note.mode == Mode::Auto
            && (visible_share < 0.75
                || winner == 2
                || auto_asset.is_some_and(|name| masked_kinds.contains(&name)));
        let key = match note.mode {
            Mode::Auto => winner,
            Mode::Image => 0,
            Mode::Terrain => 1,
            Mode::Generated => self
                .info
                .generated
                .iter()
                .position(|g| Some(&g.id) == note.placement.as_ref())
                .and_then(|i| u16::try_from(start + i).ok())
                .filter(|k| self.visible.contains(k))
                .ok_or_else(|| invalid("画面にある生成物の ID を指定してください"))?,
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
                    .filter(|k| self.visible.contains(k))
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
            k if usize::from(k) >= start => Subject::Generated {
                instance: generated(k).clone(),
            },
            _ => Subject::Manual {
                placement: item(key).clone(),
            },
        };
        let manual_candidates = ranked
            .iter()
            .filter(|p| p.0 >= 3 && usize::from(p.0) < start)
            .map(|p| item(p.0).id.clone())
            .collect();
        let target = Target {
            paths: if key == 1 {
                self.path_pieces(note, &selected)
            } else {
                Vec::new()
            },
            route: None,
            generated_candidates: ranked
                .iter()
                .filter(|p| usize::from(p.0) >= start)
                .map(|p| generated(p.0).id.clone())
                .collect(),
            landscape: None,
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
            for (i, &p) in stroke.points.iter().enumerate() {
                if mask[(p[1] * w + p[0]) as usize] == 0 {
                    continue;
                }
                let end = i == 0 || i + 1 == stroke.points.len();
                if end || i % 12 == 0 {
                    segment(size, p, p, if end { 5 } else { 2 }, |j| {
                        set(
                            j,
                            if i == 0 {
                                [80, 255, 187, 255]
                            } else {
                                [255, 206, 96, 255]
                            },
                        )
                    });
                }
            }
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
