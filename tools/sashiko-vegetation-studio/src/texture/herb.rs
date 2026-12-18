//! Authored in organ coordinates. No external photography enters the atlas.
use super::{Filter, Image, Result, leaf};
use crate::raster::Panel;
use sashiko_vegetation_cook::{
    Vec3,
    cooked::TreeMap,
    herb::{HerbAsset, HerbKind, Tile},
};
use std::{
    f32::consts::{PI, TAU},
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

const SIDE: usize = TreeMap::Twigs.side();

pub struct HerbMaps {
    pub color: Image,
    pub detail: Image,
}

impl HerbMaps {
    pub fn bake(plants: &[&HerbAsset]) -> Self {
        use super::relief::Atlas;
        let flowers = plants[0].kind().is_flower();
        let mut color = paint(plants);
        for plant in plants {
            for side in [false, true] {
                project(&mut color, plant, side);
            }
        }
        let detail = leaf::bake(
            &color,
            if flowers {
                Atlas::Flowers
            } else {
                Atlas::Understory
            },
        );
        Self { color, detail }
    }
    pub fn color_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(TreeMap::Twigs.mip_bytes());
        bytes.extend_from_slice(self.color.pixels.as_flattened());
        let mut prev = &self.color;
        let mut mip;
        while prev.side > 1 {
            let mut next = prev.half(Filter::Cutout);
            if next.side >= 8 {
                next.preserve_coverage::<16>(prev, 4);
            }
            bytes.extend_from_slice(next.pixels.as_flattened());
            mip = next;
            prev = &mip;
        }
        bytes
    }
    pub fn detail_bytes(&self) -> Vec<u8> {
        leaf::mips(&self.detail, &self.color)
    }
    pub fn save(&self, out: &Path, names: [&str; 2]) -> Result<()> {
        for ((name, map), bytes) in names
            .into_iter()
            .zip(TreeMap::FOLIAGE)
            .zip([self.color_bytes(), self.detail_bytes()])
        {
            if map.mip_bytes() != bytes.len() {
                return Err(format!("unexpected mip size for {name}").into());
            }
            let mut file = BufWriter::new(File::create(out.join(format!("{name}.rgba")))?);
            let n = map.side() as u32;
            for value in [n, n, n.ilog2() + 1] {
                file.write_all(&value.to_le_bytes())?;
            }
            file.write_all(&bytes)?;
            file.flush()?;
        }
        Ok(())
    }
}

fn project(image: &mut Image, asset: &HerbAsset, side: bool) {
    // Bake a pair of unlit, depth-tested views of the actual high-detail
    // clump. At distance all variants of a species share these two views.
    let [x, y, _, _] = Tile::View(asset.kind(), side).rect();
    let n = SIDE / 4;
    let mut pixels = vec![[70, 100, 42, 0]; n * n];
    let mut frame = Panel {
        pixels: &mut pixels,
        depth: vec![f32::NEG_INFINITY; n * n],
        width: n,
        side: n,
        offset: 0,
        shaded: false,
    };
    let right = if side { Vec3::Z } else { Vec3::X };
    let front = right.cross(Vec3::Y);
    let projection = asset.projection(side);
    let m = &projection.mesh;
    let half = projection.half;
    for tri in m.indices.as_chunks::<3>().0 {
        let v = tri.map(|i| m.vertices[i as usize]);
        let screen = v.map(|vertex| {
            let p = vertex.position;
            Vec3::new(
                (0.5 + 0.46 * right.dot(p) / half) * n as f32,
                (0.96 - 0.92 * p.y() / projection.height) * n as f32,
                front.dot(p),
            )
        });
        frame.draw(v, screen, image);
    }
    for (j, row) in pixels.chunks_exact(n).enumerate() {
        let i = (y * n + j) * SIDE + x * n;
        image.pixels[i..i + n].copy_from_slice(row);
    }
}

fn paint(plants: &[&HerbAsset]) -> Image {
    use Tile::*;
    let flowers = plants[0].kind().is_flower();
    let tiles: &[Tile] = if flowers {
        &[
            Leaf, DryLeaf, Stem, Ray, Blue, Gold, Pollen, Bud, YellowHead, BlueHead,
        ]
    } else {
        &[Blade, Straw, Culm, Plume, Frond, PaleFrond, Bamboo, Young]
    };
    let mut image = Image::build(SIDE, |_, _| [71, 105, 47, 0]);
    for &tile in tiles {
        let petals = match tile {
            YellowHead | BlueHead => {
                let kind = if tile == BlueHead {
                    HerbKind::BlueFlower
                } else {
                    HerbKind::YellowFlower
                };
                let Some(plant) = plants.iter().find(|p| p.kind() == kind) else {
                    continue;
                };
                plant.petals
            }
            _ => 0,
        };
        let [x, y, _, h] = tile.rect();
        let n = SIDE / 4;
        for j in 0..n * h {
            for i in 0..n {
                let u = ((i as f32 + 0.5) / n as f32 - 0.5) / 0.46;
                let t = (0.96 - (j as f32 + 0.5) / (n * h) as f32) / 0.92;
                let pixel = texel(tile, u, t, petals);
                image.pixels[(y * n + j) * SIDE + x * n + i] = pixel;
            }
        }
        if matches!(tile, Gold | Pollen) {
            // Vogel spiral of individual florets on the disk.
            let count = if tile == Gold { 330 } else { 32 };
            for k in 0..count {
                let (s, c) = (k as f32 * 2.399_963_1).sin_cos();
                let r = (k as f32 / count as f32).sqrt() * if tile == Gold { 0.35 } else { 0.235 };
                let cx = ((x as f32 + 0.5 + r * c) * n as f32) as usize;
                let cy = ((y as f32 + 0.5 + r * s) * n as f32) as usize;
                let width: usize = if tile == Gold { 4 } else { 9 };
                for y in cy - width..=cy + width {
                    for x in cx - width..=cx + width {
                        let dx = x as f32 - cx as f32;
                        let dy = y as f32 - cy as f32;
                        if dx * dx + dy * dy <= (width * width) as f32 {
                            let glow = 0.88 + 0.13 * (k as f32 * 11.4).cos() - (dy + dx) * 0.042;
                            image.pixels[y * SIDE + x] = tint([251., 191., 26.], glow, true);
                        }
                    }
                }
            }
        }
    }
    image
}

fn tint(rgb: [f32; 3], light: f32, visible: bool) -> [u8; 4] {
    let [r, g, b] = rgb.map(|v| (v * light) as u8);
    [r, g, b, if visible { 255 } else { 0 }]
}

fn texel(tile: Tile, x: f32, t: f32, petals: u8) -> [u8; 4] {
    use Tile::*;
    let a = x.abs();
    let speckle = 0.03 * (x * 175. + t * 245.).sin() * (x * 271. - t * 96.).cos();
    let tone = 0.66 + 0.39 * t + 0.06 * x + speckle;
    let rib = if a < 0.041 { 0.25 } else { 0. };
    let parallel = 0.056 * (x * 42. + 0.4 * (t * 13.).sin()).cos();
    let inside = (-0.01..=1.01).contains(&t);
    let y = t * 2. - 1.;
    let r = x.hypot(y);
    match tile {
        Frond | PaleFrond => fern(tile, x, t, speckle),
        Plume => {
            // A tapered triangle carries several grains off a fine central axis.
            let row = (t * 5. + 0.23 * x.signum() - 0.38 * a).fract();
            let grain = (row * PI).sin().max(0.);
            let w = 0.18 + 0.81 * grain * (t * 5.2).clamp(0., 1.);
            tint(
                [206., 192., 119.],
                tone + 0.19 * grain + rib,
                inside && a < w,
            )
        }
        Blade | Straw | Culm | Stem => {
            let c = match tile {
                Straw => [163., 129., 64.],
                Culm | Stem => [106., 134., 54.],
                _ => [115., 153., 59.],
            };
            tint(c, tone + parallel + rib * 0.55, inside && a <= 1.045)
        }
        Bamboo | Young | Leaf | DryLeaf => {
            let c = match tile {
                Bamboo => [64., 117., 54.],
                Young => [110., 155., 70.],
                DryLeaf => [137., 104., 65.],
                _ => [78., 119., 53.],
            };
            let w = 0.25 + 0.78 * (t.clamp(0., 1.) * 2.45).sin().sqrt();
            let edge = matches!(tile, Bamboo | Young) && a > w - 0.083;
            tint(
                if edge { [161., 174., 113.] } else { c },
                tone + parallel + rib,
                inside && a < w,
            )
        }
        Ray | Blue => {
            let is_blue = tile == Blue;
            let c = if is_blue {
                if t < 0.25 + 0.035 * (x * 15.).cos() {
                    [249., 245., 237.]
                } else {
                    [55. + 36. * t, 82. + 46. * t, 213. + 39. * t]
                }
            } else if t < 0.31 + 0.044 * (x * 14.).sin() {
                [66., 38., 16.]
            } else {
                [255., 149. + 49. * t, 6.]
            };
            let w = if is_blue {
                (1. - (t - 0.59).powi(2) * 5.91).max(0.).sqrt() * 0.89 + 0.07
            } else {
                (1. - ((t - 0.54) * 2.16).max(0.).powi(2)).max(0.).sqrt() * 0.98
            };
            tint(
                c,
                0.91 + 0.11 * t - 0.11 * a * a + 0.072 * (x * 23. + t * 1.7).sin() + speckle,
                inside && a < w,
            )
        }
        Gold | Pollen => {
            let c = if tile == Gold {
                if r < 0.81 {
                    [138., 77., 8.]
                } else {
                    [53., 31., 17.]
                }
            } else {
                [248., 246., 225.]
            };
            tint(c, 1.05 + speckle * 4., r < 0.99)
        }
        Bud => tint([134., 133., 67.], tone + parallel * 3., x * x + y * y < 1.),
        BlueHead | YellowHead => {
            let blue = tile == BlueHead;
            let k = f32::from(petals);
            let petal = ((y.atan2(x) * k / TAU + 0.5).rem_euclid(1.) - 0.5) * 2.;
            let c = if r < 0.24 {
                [249., 214., 97.]
            } else if !blue && r < 0.35 {
                [55., 37., 17.]
            } else if blue {
                [79., 116., 247.]
            } else {
                [255., 195., 27.]
            };
            tint(c, 0.96 + speckle, r < 1. - petal.powi(2) * 0.46)
        }
        View(..) => unreachable!(),
    }
}

// The rachis, alternating pinnae and individual pinnules have separate
// coordinates. Their lengths taper toward both the base and the frond tip.
fn fern(tile: Tile, x: f32, t: f32, grain: f32) -> [u8; 4] {
    let a = x.abs();
    let green = if tile == Tile::Frond {
        [66., 125., 49.]
    } else {
        [103., 149., 65.]
    };
    if !(0.0..=1.).contains(&t) {
        return tint(green, 0.8, false);
    }
    if a < 0.021 - 0.016 * t {
        return tint([158., 168., 76.], 0.68 + t * 0.34, true);
    }
    let side = x.signum();
    let rank = (t - 0.116) * 20.6 - a * (0.75 + 0.56 * t) + side * 0.18 + 0.14 * (t * 17.).sin();
    let i = rank.round();
    let phase = i * 4.51 + side + if tile == Tile::Frond { 0. } else { 11.6 };
    let age = i / 18.;
    let length = ((age * 0.92 + 0.08) * PI).sin().max(0.).powf(0.48)
        * (1.08 - age * 0.26)
        * (0.95 + 0.074 * phase.sin());
    let u = a / length.max(0.01);
    let vein = rank - i + 0.11 * (phase * 0.44).cos() + u * u * (0.22 + 0.18 * phase.cos());
    let width = (0.48 - 0.15 * u * u) * (1. - 0.21 * age) * (1. - u.powi(9)).max(0.).sqrt();
    let row = u * (8. + 6.4 * length) - 0.42 * vein.abs() + vein.signum() * 0.17;
    let rib = (row - row.round()).abs();
    let leaf = (1. - 4.1 * rib * rib).max(0.).sqrt();
    let inside = (0.0..=18.).contains(&i)
        && u < 1.
        && (vein.abs() < 0.038 || vein.abs() < width * (0.18 + 0.82 * leaf));
    let light =
        0.69 + 0.18 * t + 0.12 * u + 0.13 * leaf + 0.08 * (i * 27.).cos() + 0.08 * vein + grain;
    tint(
        green,
        if vein.abs() < 0.036 || rib < 0.056 {
            light + 0.19
        } else {
            light
        },
        inside,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_vegetation_cook::Recipe;
    use sashiko_vegetation_cook::herb::{build_asset, grow};

    #[test]
    fn middle_distance_keeps_the_edited_petals_of_each_flower() {
        let flower = |kind: HerbKind, petals| {
            let mut d = kind.design().unwrap();
            d.petals = petals;
            build_asset(&grow(&d).unwrap()).unwrap()
        };
        let blue = flower(HerbKind::BlueFlower, 5);
        let yellow = flower(HerbKind::YellowFlower, 10);
        let atlas = paint(&[&yellow, &blue]);
        // Count disconnected lobes along a ring outside the disk.
        for (tile, count) in [(Tile::BlueHead, 5), (Tile::YellowHead, 10)] {
            let [x, y, _, _] = tile.rect();
            let alpha = |angle: f32| {
                let (s, c) = angle.sin_cos();
                let sample =
                    |cell: usize, v| ((cell as f32 + 0.5 + 0.36 * v) * (SIDE / 4) as f32) as usize;
                atlas.pixels[sample(y, s) * SIDE + sample(x, c)][3] != 0
            };
            let samples = (0..=720).map(|i| alpha(i as f32 * TAU / 720.));
            let rays = samples
                .clone()
                .zip(samples.skip(1))
                .filter(|&(a, b)| !a && b)
                .count();
            assert_eq!(rays, count);
        }
    }
}
