//! Combine the local peeling history with the grain of the original pine
//! scan. Only small-scale residuals can modify the surface. Do not copy a
//! second set of large cracks or the colour of another species onto the stem.
use super::super::relief::Grid;
use super::{Image, Maps, Surface, bark, noise, pixel};
use sashiko_vegetation_cook::tree::pine::bark::{
    COLLAR_END, Cork, CorkTile, DISTAL_START, SHAFT_MARGIN, Weather, shaft_width,
};
mod lamina;

pub(super) struct Grain {
    // Luminance, normal x/y (OpenGL), perceptual roughness.
    detail: Vec<[f32; 4]>,
    side: usize,
}

impl Grain {
    pub fn from_scan(image: Image) -> Self {
        let side = image.side;
        let grid = Grid::Tile(side);
        let mut detail = vec![[0.; 4]; side * side];
        for channel in 0..4 {
            let field: Vec<_> = image.pixels.iter().map(|p| f32::from(p[channel])).collect();
            let low = grid.smooth(&grid.smooth(&grid.smooth(&grid.smooth(&field, 1), 2), 4), 8);
            for (i, out) in detail.iter_mut().enumerate() {
                out[channel] = (field[i] - low[i]).clamp(-45., 45.);
            }
        }
        Self { detail, side }
    }
}

pub(super) fn bake(grain: &Grain, original: &Image, kind: Surface) -> Maps {
    let n = grain.side;
    let layers = CorkTile::grow(kind as u64 + 61);
    let mut relief = Vec::with_capacity(n * n);
    let mut orm = Vec::with_capacity(n * n);
    let color = Image::build(n, |x, y| {
        let uv = [x as f32 / n as f32, y as f32 / n as f32];
        let src = original.at(x, y);
        let luma = super::light(src);
        let split = (1.0 - luma * 3.5).clamp(0., 1.);
        let pigment = (f32::from(src[0]) - f32::from(src[1]) - 64.) / 128.;
        let fibre = noise(uv, 231, 67);
        let fine = lamina::sample(uv, fibre, pigment);
        let coarse = layers.sample(uv);
        let skin = Cork {
            age: fine.age * 0.76 + coarse.age * 0.24,
            edge: (fine.edge * 0.85).max(0.69 * coarse.edge),
            recess: (fine.recess * 0.90).max(0.76 * coarse.recess),
            height: fine.height * 0.87 + coarse.height * 0.66,
        };
        let patina = noise(uv, 11, 8) + 0.48 * noise(uv, 43, 17);
        let fleck = noise(uv, 71, 49);
        let [light, _, _, rough] = grain.detail[y * n + x];
        // Fragments between the broad bark islands and the fine laminae.
        // Shaft charts inherit this same bed, including the collar.
        let patch = Weather::bed(uv);
        let (tone, rust, contrast, roughness, depth) = if kind == Surface::OuterBark {
            let age = uv[0].min((1. - uv[0]) * 8.);
            let warm = ((age - 0.425) * 3.6).clamp(0., 1.);
            let soil = ((0.395 - age) * 4.).clamp(0., 1.);
            let peeled =
                (1. - 2.7 * skin.age).max(0.) * (0.68 + 0.76 * patina + 0.43 * fleck).clamp(0., 1.);
            (
                117. + 3. * warm + patina * 13. + fleck * 9. - soil * 27. - 7. * skin.age,
                (0.158
                    + 0.27 * warm
                    + 0.088 * patina
                    + 0.055 * fleck
                    + 0.166 * pigment
                    + 0.32 * peeled
                    - 0.17 * skin.age)
                    .clamp(0., 0.65),
                121.,
                207. + 9. * skin.age,
                0.39,
            )
        } else {
            let fresh = 0.99 + 0.12 * patina + 0.09 * fleck + 0.19 * pigment - 0.35 * patch.grey;
            let age = skin.age;
            let warmth = fresh - 0.685 * age;
            (
                111. + patina * 9. + fleck * 6. - age * 4. + 28. * patch.stain,
                warmth.clamp(0.05, 1.),
                98.,
                168. + 25. * age + 18. * patch.grey,
                0.31 + 0.11 * age,
            )
        };
        let strength = if kind == Surface::OuterBark {
            0.93
        } else {
            1.22
        };
        let value = tone
            + (luma - 0.45) * contrast
            + fibre * 5.
            + 0.45 * light
            + strength * (17. * skin.edge - 21. * skin.recess);
        let ao = 248. - 91. * split - strength * 57. * skin.recess;
        orm.push([
            ao as u8,
            (roughness + 17. * split + patina * 8. + rough * 0.45) as u8,
            0,
            255,
        ]);
        let lift = if kind == Surface::OuterBark {
            0.016
        } else {
            0.064
        };
        relief.push(
            depth * (luma - 0.086 * split + 0.038 * fibre)
                + strength * skin.height
                + lift * patch.rise,
        );
        pixel([
            value * (1.044 + 0.408 * rust),
            value * (1.0 - 0.082 * rust),
            value * (0.971 - 0.325 * rust),
        ])
    });
    let mut normal = bark::relief(n, &relief);
    for (p, &[_, u, v, _]) in normal.pixels.iter_mut().zip(&grain.detail) {
        // The scan's +Y points up the image, our chart's +V goes down.
        let [x, y, z, _] = p.map(|c| f32::from(c) - 127.5);
        *p = encode([x + u * 0.51, y - v * 0.51, z]);
    }
    Maps {
        color,
        normal,
        orm: Image {
            side: n,
            pixels: orm,
        },
    }
}

// Each output row covers 2.5 rows of the source. Average the fractional
// end rows too, so a thin fissure cannot fall between successive samples.
// Two overlapping strips preserve the period as their footprint narrows.
// Both run forwards to preserve the sign of the tangent-space normal.
fn wrapped(image: &Image, x: usize, y: usize, stretch: usize, width: f32) -> [u8; 4] {
    let n = image.side;
    let row = y * 5 / 2;
    let weights = if y.is_multiple_of(2) {
        [2, 2, 1]
    } else {
        [1, 2, 2]
    };
    let strip = |left: f32| {
        let mut sum = [0_u32; 4];
        for (dy, weight) in weights.into_iter().enumerate() {
            let sy = (row + dy) % n;
            for i in 0..stretch {
                let sx = n as f32 + (left + i as f32 + 0.5) * width;
                for (s, byte) in sum.iter_mut().zip(image.at(sx as usize % n, sy)) {
                    *s += weight * u32::from(byte);
                }
            }
        }
        sum.map(|s| s as f32 / (stretch * 5) as f32)
    };
    let left = (x * stretch) as f32;
    let u = (left + stretch as f32 * 0.5) / n as f32;
    let a = if u >= 0.66 {
        strip(left - n as f32)
    } else if u <= 0.34 || width == 1. {
        strip(left)
    } else {
        let a = strip(left);
        let b = strip(left - n as f32);
        let t = (u - 0.34) / 0.32;
        let t = t * t * (3. - 2. * t);
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    };
    a.map(|v| v.round() as u8)
}

// Resample the finished normals with the colour and ORM. Differentiating
// after resampling would amplify the longitudinal gradient.
pub(super) fn shaft(bole: &Maps, kind: Surface) -> Maps {
    let n = bole.color.side;
    // Keep the square tile's pixel budget. A long limb needs twice the
    // axial resolution of a root. Both advance 2.5 source rows per texel.
    let stretch = if kind == Surface::Root { 2 } else { 4 };
    let (w, h) = (n / stretch, n * stretch);
    let mut vectors = Vec::with_capacity(w * h);
    let mut orm = Vec::with_capacity(w * h);
    let color = Image::build_rect(w, h, |x, y| {
        let v = (y as f32 + 0.5) / h as f32;
        let u = (x as f32 + 0.5) / w as f32;
        let sy = y * 5 / 2 % n;
        let width = shaft_width(kind, v);
        let uv = [u, sy as f32 / n as f32];
        let [ao, rough, metal, alpha] = wrapped(&bole.orm, x, y, stretch, width);
        let normal = wrapped(&bole.normal, x, y, stretch, width);
        let base = wrapped(&bole.color, x, y, stretch, width);
        let patina = noise(uv, 11, 8) + 0.48 * noise(uv, 43, 17);
        let t = ((v - COLLAR_END) / (DISTAL_START - COLLAR_END)).clamp(0., 1.);
        let t = t + 0.61 * patina * t * (1. - t);
        let fade = ((1. - v) / SHAFT_MARGIN).min(1.);
        let f = t * t * (3. - 2. * t) * fade;
        // Weathered roots are duller and rougher; young shoots warmer.
        let wear = if kind == Surface::Root { f } else { -0.33 * f };
        let [nx, ny, nz, _] = normal.map(|b| f32::from(b) - 127.5);
        let gain = 1. + 0.13 * wear;
        vectors.push(encode([nx * gain, ny * gain, nz]));
        orm.push([
            ao,
            (f32::from(rough) + 12. * wear).round() as u8,
            metal,
            alpha,
        ]);
        let [r, g, b, _] = base.map(f32::from);
        pixel([
            r * (1. - 0.209 * wear),
            g * (1. - 0.041 * wear),
            b * (1. + 0.092 * wear),
        ])
    });
    let mut maps = Maps {
        color,
        normal: Image {
            side: w,
            pixels: vectors,
        },
        orm: Image {
            side: w,
            pixels: orm,
        },
    };
    if kind == Surface::Limb {
        limb_weather(&mut maps);
    }
    maps
}

// Let the long strips pass over several repeats of the fine grain. Keep
// the exact wood match across the insertion and fade out before twigs.
fn limb_weather(maps: &mut Maps) {
    let w = maps.color.side;
    let h = maps.color.height();
    let mut lift = vec![0.; w * h];
    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        let take = ((v - COLLAR_END) / 0.055).clamp(0., 1.);
        let age = ((DISTAL_START - v) / (DISTAL_START - COLLAR_END)).clamp(0., 1.);
        let weight = take * take * (3. - 2. * take) * (age * 2.5).min(1.);
        if weight == 0. {
            continue;
        }
        for x in 0..w {
            let i = y * w + x;
            let u = (x as f32 + 0.5) / w as f32;
            let patch = Weather::limb([u, v], age);
            lift[i] = weight * patch.rise;
            weather_color(
                &mut maps.color.pixels[i],
                &mut maps.orm.pixels[i],
                patch,
                weight,
            );
        }
    }
    for y in 1..h - 1 {
        let v = (y as f32 + 0.5) / h as f32;
        if !(COLLAR_END..DISTAL_START).contains(&v) {
            continue;
        }
        for x in 0..w {
            let i = y * w + x;
            let dx = lift[y * w + (x + w - 1) % w] - lift[y * w + (x + 1) % w];
            let dy = lift[i - w] - lift[i + w];
            let [a, b, c, _] = maps.normal.pixels[i].map(|v| f32::from(v) - 127.5);
            maps.normal.pixels[i] = encode([a + dx * 28., b + dy * 39., c]);
        }
    }
}

pub(super) fn weather_color(rgb: &mut [u8; 4], orm: &mut [u8; 4], patch: Weather, weight: f32) {
    let [r, g, b, _] = rgb.map(f32::from);
    let old = weight * patch.grey;
    let tint = weight * (68. * patch.stain - 3. * patch.grey);
    // Reduce chroma towards warm grey even on the least saturated
    // patches. A constant RGB offset can turn these blue in the shade.
    *rgb = pixel([
        r + tint - old * (r - g) * 0.72,
        g + tint,
        b + tint + old * (g - b) * 0.64,
    ]);
    orm[1] = (f32::from(orm[1]) + 24. * old).round() as u8;
}

pub(super) fn root_normal(root: [u8; 4], stem: [u8; 4], [c, s]: [f32; 2], weight: f32) -> [u8; 4] {
    let [x, y, z, _] = stem.map(|n| n as f32 - 127.5);
    let projected = [c * x + s * y, c * y - s * x, z];
    encode(std::array::from_fn(|i| {
        (1. - weight) * (root[i] as f32 - 127.5) + weight * projected[i]
    }))
}

fn encode(values: [f32; 3]) -> [u8; 4] {
    let scale = 127.5 / values.iter().map(|x| x * x).sum::<f32>().sqrt();
    let [x, y, z] = values.map(|v| (127.5 + scale * v).round() as u8);
    [x, y, z, 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collar_normals_follow_the_turn_and_release_the_root() {
        let flat = [128, 128, 255, 255];
        let slope = encode([0.6, 0., 0.8]);
        let [x, y, z, a] = root_normal(flat, slope, [0., 1.], 1.);
        assert!(x.abs_diff(128) <= 1 && y.abs_diff(51) <= 1 && z.abs_diff(230) <= 1);
        assert_eq!(a, 255);
        assert_eq!(root_normal(flat, slope, [0., 1.], 0.), flat);
        assert_eq!(root_normal(flat, slope, [1., 0.], 1.), slope);
    }

    #[test]
    fn old_cork_keeps_warm_neutrals_and_wraps_at_twig_scars() {
        for base in [[108, 104, 101, 255], [176, 110, 75, 255], [46, 46, 46, 255]] {
            let mut color = base;
            let mut orm = [235, 180, 0, 255];
            weather_color(
                &mut color,
                &mut orm,
                Weather {
                    grey: 1.,
                    stain: 0.,
                    rise: 1.,
                },
                1.,
            );
            assert!(color[0] >= color[1] && color[1] >= color[2]);
            assert!(color[0] - color[2] <= base[0] - base[2]);
            assert!(orm[1] > 180);
        }
        for y in 0..256 {
            let v = COLLAR_END + (DISTAL_START - COLLAR_END) * y as f32 / 256.;
            let a = Weather::limb([0., v], 0.5);
            let b = Weather::limb([1., v], 0.5);
            assert!((a.rise - b.rise).abs() < 0.001);
            assert!((a.stain - b.stain).abs() < 0.001);
        }
    }

    #[test]
    fn primary_limb_has_large_remnants_without_bleeding_into_twigs() {
        let w = 64;
        let h = w * 16;
        let flat = |pixel| Image::build_rect(w, h, |_, _| pixel);
        let mut maps = Maps {
            color: flat([158, 99, 75, 255]),
            orm: flat([210, 175, 0, 255]),
            normal: flat([128, 128, 255, 255]),
        };
        limb_weather(&mut maps);
        let mut coarse = Vec::new();
        for y in (0..h).step_by(16) {
            let v = y as f32 / h as f32;
            let band = &maps.color.pixels[y * w..(y + 16) * w];
            if v >= DISTAL_START || v + 16. / h as f32 <= COLLAR_END {
                assert!(band.iter().all(|&p| p == [158, 99, 75, 255]));
            }
            if (0.33..0.50).contains(&v) {
                for x in (0..w).step_by(8) {
                    let avg = band
                        .chunks_exact(w)
                        .flat_map(|row| &row[x..x + 8])
                        .map(|p| usize::from(p[0]))
                        .sum::<usize>()
                        / 128;
                    coarse.push(avg);
                }
            }
        }
        assert!(coarse.iter().max().unwrap() - coarse.iter().min().unwrap() > 25);
        assert!(maps.normal.pixels.iter().any(|p| p[0].abs_diff(128) > 12));
        assert!(maps.orm.pixels.iter().all(|p| p[0] == 210 && p[2] == 0));
    }

    #[test]
    fn the_collar_starts_on_the_bole_and_weathers_towards_the_tip() {
        let n = 128;
        let base = Image::build(n, |_, _| [128; 4]);
        let grain = Grain::from_scan(Image::build(n, |x, y| [((x * 19 + y * 73) % 256) as u8; 4]));
        let bole = bake(&grain, &base, Surface::Bole);
        let [root, limb] = [Surface::Root, Surface::Limb].map(|kind| shaft(&bole, kind));
        for (chart, stretch) in [(&root, 2), (&limb, 4)] {
            let width = n / stretch;
            let height = n * stretch;
            for map in [&chart.color, &chart.normal, &chart.orm] {
                assert_eq!((map.side, map.height()), (width, height));
                assert_eq!(map.pixels.len(), n * n);
            }
            // A collar starts with the same filtered samples as the bole.
            // Check a whole number of source rows, then the overlapping half.
            for y in 0..(height as f32 * COLLAR_END) as usize {
                let ys = [0, 1, 2, 3, 4].map(|k| (5 * y + k) / 2 % n);
                for x in 0..width {
                    let mean = |image: &Image| {
                        let mut sum = [0_u32; 4];
                        for sy in ys {
                            for sx in x * stretch..(x + 1) * stretch {
                                for (s, b) in sum.iter_mut().zip(image.at(sx, sy)) {
                                    *s += u32::from(b);
                                }
                            }
                        }
                        sum.map(|v| (v as f32 / (5 * stretch) as f32).round() as u8)
                    };
                    assert_eq!(chart.color.at(x, y), mean(&bole.color));
                    assert_eq!(chart.orm.at(x, y), mean(&bole.orm));
                    let [r, g, b, _] = mean(&bole.normal).map(|v| f32::from(v) - 127.5);
                    assert_eq!(chart.normal.at(x, y), encode([r, g, b]));
                }
            }
        }
        let sum = |maps: &Maps| {
            let mut pigment = 0.;
            let mut roughness = 0.;
            for y in maps.color.height() * 2 / 3..maps.color.height() * 9 / 10 {
                for x in 0..maps.color.side {
                    let [r, _, b, _] = maps.color.at(x, y);
                    pigment += f32::from(r) - f32::from(b);
                    roughness += f32::from(maps.orm.at(x, y)[1]);
                }
            }
            (pigment, roughness)
        };
        let (root_red, root_roughness) = sum(&root);
        let (tip_red, tip_roughness) = sum(&limb);
        assert!(tip_red > root_red * 1.5);
        assert!(root_roughness > tip_roughness);
    }

    #[test]
    fn tapered_sampling_wraps_and_preserves_the_last_mip_rows() {
        use crate::texture::Filter;
        let source = Image::build(128, |x, y| [(x / 16 * 32) as u8, y as u8, 0, 255]);
        for (kind, stretch) in [(Surface::Limb, 4), (Surface::Root, 2)] {
            let (w, h) = (source.side / stretch, source.side * stretch);
            // The texels just outside the chart agree with the opposite
            // end even when only a fraction of the source strip is visible.
            for y in 0..h {
                let width = shaft_width(kind, (y as f32 + 0.5) / h as f32);
                assert_eq!(
                    wrapped(&source, 0, y, stretch, width),
                    wrapped(&source, w, y, stretch, width)
                );
            }
            let map = Image::build_rect(w, h, |_, y| [if y < h / 2 { 0 } else { 240 }; 4]);
            let bytes = map.mips(Filter::Linear);
            let expected: usize = (0..=h.ilog2())
                .map(|i| (w >> i).max(1) * (h >> i).max(1) * 4)
                .sum();
            assert_eq!(bytes.len(), expected);
            assert_eq!(&bytes[expected - 4..], &[120; 4]);
        }
    }

    #[test]
    fn the_scan_adds_grain_without_setting_the_palette_or_the_relief_pattern() {
        let n = 128;
        let base = Image::build(n, |_, _| [128; 4]);
        let neutral = Grain::from_scan(Image::build(n, |_, _| [128; 4]));
        let warm = Grain::from_scan(Image::build(n, |_, _| [201, 81, 61, 173]));
        assert_eq!(neutral.detail, warm.detail);
        assert!(neutral.detail.iter().all(|p| *p == [0.; 4]));
        let impulse = Grain::from_scan(Image::build(n, |x, y| {
            if x == 0 && y == 0 { [180; 4] } else { [128; 4] }
        }));
        assert!(impulse.detail[0][0] > 0.);
        assert!(impulse.detail[n - 1][0] < 0.);
        assert_eq!(impulse.detail[1], impulse.detail[n - 1]);
        let a = bake(&neutral, &base, Surface::Bole);
        let b = bake(&impulse, &base, Surface::Bole);
        for (p, q) in [
            (&a.color, &b.color),
            (&a.normal, &b.normal),
            (&a.orm, &b.orm),
        ] {
            assert_ne!(p.at(0, 0), q.at(0, 0));
            assert_eq!(p.at(40, 40), q.at(40, 40));
        }
    }

    #[test]
    fn fresh_cork_is_warmer_than_weathered_cork_on_uniform_input() {
        let n = 128;
        let base = Image::build(n, |_, _| [128; 4]);
        let grain = Grain::from_scan(Image::build(n, |_, _| [128; 4]));
        let outer = bake(&grain, &base, Surface::OuterBark);
        let bed = bake(&grain, &base, Surface::Bole);
        let redness = |m: &Maps, x: usize| {
            (0..n)
                .map(|y| {
                    let [r, g, b, a] = m.color.at(x, y);
                    assert!(r >= g && g >= b && a == 255);
                    f32::from(r - b) / f32::from(r)
                })
                .sum::<f32>()
                / n as f32
        };
        let old = redness(&outer, n / 5);
        assert!(old < 0.31);
        assert!(old + 0.13 < redness(&outer, 3 * n / 4));
        assert!(old + 0.15 < redness(&bed, n / 5));
        assert_ne!(outer.normal.pixels, bed.normal.pixels);
        let mut occluded = 0;
        for (&a, &b) in outer.orm.pixels.iter().zip(&bed.orm.pixels) {
            assert_eq!((a[2], b[2]), (0, 0));
            assert!(a[1] > b[1]);
            if b[0] < 230 {
                occluded += 1;
            }
        }
        assert!(occluded > n);
    }
}
