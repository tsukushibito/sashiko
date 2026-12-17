//! Orthographic maps use the same frame contract as camera captures.
//! X points right, Z down, depth preserves elevation behind every marker.
use super::*;
use crate::storage;
use std::io::{BufWriter, Write};

struct Sheet {
    image: Image,
    labels: Vec<u16>,
    center: [f32; 2],
    metres: f32,
}

impl Sheet {
    fn dot(&mut self, xz: [f32; 2], label: u16, fill: [u8; 3], radius: i32) {
        let [w, h] = self.image.size.map(|n| n as i32);
        let [x, y] = std::array::from_fn(|i| {
            ((xz[i] - self.center[i]) / self.metres + self.image.size[i] as f32 * 0.5).floor()
                as i32
        });
        for v in (y - radius).max(0)..=(y + radius).min(h - 1) {
            for u in (x - radius).max(0)..=(x + radius).min(w - 1) {
                let d = (u - x).pow(2) + (v - y).pow(2);
                if d > radius * radius {
                    continue;
                }
                let i = (v * w + u) as usize;
                if self.labels[i] == 0 {
                    continue;
                }
                self.labels[i] = label;
                let color = if d > (radius - 1).pow(2) {
                    [20, 30, 38]
                } else {
                    fill
                };
                self.image.rgba[i * 4..i * 4 + 3].copy_from_slice(&color);
            }
        }
    }
}

pub fn write_overview(
    path: &Path,
    layers: &Layers,
    (reference, rules): (&BiomeMap, sashiko::authoring::world::TerrainRules),
    revision: Digest,
    viewpoint: Viewpoint,
    backend: &str,
    after: bool,
) -> Result<()> {
    viewpoint.validate().map_err(invalid)?;
    if !viewpoint.overhead {
        return Err(invalid("expected an overhead viewpoint"));
    }
    let map = layers
        .biomes
        .as_deref()
        .ok_or_else(|| invalid("バイオームをクックしてください"))?;
    let colors = Colors::new(
        map,
        reference,
        viewpoint.layer,
        rules,
        layers.routes.as_deref(),
    )?;
    let grid = map.grid();
    let [w, h] = viewpoint.extent;
    let n = (w as usize) * (h as usize);
    let world = grid
        .dimensions
        .map(|v| f32::from(v) * f32::from(grid.region_m));
    let center = std::array::from_fn(|i| grid.origin[i] as f32 + 0.5 * world[i]);
    let metres = (world[0] / w as f32).max(world[1] / h as f32) * 1.035;
    let mut sheet = Sheet {
        image: Image {
            size: [w, h],
            rgba: Vec::with_capacity(n * 4),
        },
        labels: Vec::with_capacity(n),
        center,
        metres,
    };
    let mut depths = Vec::with_capacity(n);
    let extent = [
        f64::from(w) * f64::from(metres),
        f64::from(h) * f64::from(metres),
    ];
    let scale = [2. / extent[0], 2. / extent[1]];
    let height = reference
        .environment_range("elevation")
        .map_or(1., |[lo, hi]| {
            f64::from(lo.abs().max(hi.abs()).max(1024.)) * 2.1
        });
    let matrix = [
        [scale[0], 0., 0., 0.],
        [0., 0., -1. / height, 0.],
        [0., scale[1], 0., 0.],
        [
            -scale[0] * f64::from(center[0]),
            -scale[1] * f64::from(center[1]),
            0.5,
            1.,
        ],
    ];
    for v in 0..h {
        for u in 0..w {
            let xz = std::array::from_fn(|i| {
                center[i] + ([u, v][i] as f32 + 0.5 - viewpoint.extent[i] as f32 * 0.5) * metres
            });
            let Some(sample) = map.sample(xz) else {
                sheet.labels.push(0);
                depths.push(1f32);
                sheet.image.rgba.extend([24, 33, 45, 255]);
                continue;
            };
            let mut rgb = colors.color(xz);
            let step = f32::from(grid.region_m);
            let edge = (0..2).any(|i| {
                let d = (xz[i] - grid.origin[i] as f32).rem_euclid(step);
                d.min(step - d) < metres * 0.6
            });
            if edge {
                rgb = rgb.map(|v| v.saturating_add(38))
            }
            sheet.image.rgba.extend([rgb[0], rgb[1], rgb[2], 255]);
            sheet.labels.push(1);
            let depth = (0.5 - f64::from(sample.environment("elevation").unwrap()) / height) as f32;
            if !(0.0..1.).contains(&depth) {
                return Err(invalid("overview elevation outside projection"));
            }
            depths.push(depth);
        }
    }
    if viewpoint.layer == ReviewLayer::Biomes {
        // Relief and elevation contours are confined to the locator map.
        // Color comparisons of numeric fields have no lighting modulation.
        let stride = w as usize;
        let rise = |i: usize| (0.5 - depths[i]) * height as f32;
        for i in stride..n - stride {
            if i % stride == 0
                || i % stride == stride - 1
                || [i - 1, i + 1, i - stride, i + stride, i]
                    .iter()
                    .any(|&j| sheet.labels[j] == 0)
            {
                continue;
            }
            let gradient =
                (rise(i + 1) - rise(i - 1) + rise(i + stride) - rise(i - stride)) / (2. * metres);
            let contour = (rise(i) / 8.).floor() != (rise(i - 1) / 8.).floor()
                || (rise(i) / 8.).floor() != (rise(i - stride) / 8.).floor();
            let shade = 1. + 0.21 * gradient.clamp(-1., 1.) - if contour { 0.12 } else { 0. };
            for channel in &mut sheet.image.rgba[i * 4..i * 4 + 3] {
                *channel = (*channel as f32 * shade).round() as u8;
            }
        }
    }
    let mut generated = Vec::new();
    if !viewpoint.terrain_only {
        for item in map.instances() {
            let r = &map.rules()[item.rule as usize];
            if r.ground_cover {
                continue;
            }
            let label =
                u16::try_from(3 + layers.placements.len() + generated.len()).map_err(invalid)?;
            generated.push(Instance::new(item, r));
            sheet.dot(
                item.xz,
                label,
                if item.pinned {
                    [255, 172, 61]
                } else {
                    [213, 237, 228]
                },
                3,
            );
        }
        for (i, p) in layers.placements.iter().enumerate() {
            sheet.dot(
                [p.x.into(), p.z.into()],
                u16::try_from(3 + i).map_err(invalid)?,
                [255, 95, 71],
                5,
            );
        }
    }
    fs::create_dir(path)?;
    sheet.image.save(&path.join("color.png"))?;
    let mut file = BufWriter::new(fs::File::create(path.join("selection.bin"))?);
    for (label, depth) in sheet.labels.into_iter().zip(depths) {
        file.write_all(&label.to_le_bytes())?;
        file.write_all(&depth.to_le_bytes())?;
    }
    file.flush()?;
    let meta = Metadata {
        format: 1,
        revision,
        viewpoint,
        backend: backend.into(),
        after,
        viewport: [0, 0, w, h],
        focus_cell: grid.dimensions.map(|d| i32::from(d / 2)),
        exposure_ev: 0.,
        clip_from_world: matrix,
        grid: grid.clone(),
        placements: layers.placements.clone(),
        generated,
    };
    storage::write(&path.join("frame.json"), &meta)
}
