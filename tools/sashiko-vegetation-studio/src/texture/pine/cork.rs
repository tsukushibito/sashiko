//! Combine the local peeling history with the grain of the original pine
//! scan. Only small-scale residuals can modify the surface. Do not copy a
//! second set of large cracks or the colour of another species onto the stem.
use super::super::relief::Grid;
use super::{Image, Maps, Surface, bark, noise, pixel};
use sashiko_vegetation_cook::tree::pine::bark::CorkTile;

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

pub(super) fn bake(grain: &Grain, kind: Surface) -> Maps {
    let n = grain.side;
    let layers = CorkTile::grow(kind as u64 + 61);
    let mut relief = Vec::with_capacity(n * n);
    let mut orm = Vec::with_capacity(n * n);
    let color = Image::build(n, |x, y| {
        let uv = [x as f32 / n as f32, y as f32 / n as f32];
        let skin = layers.sample(uv);
        let weather = noise(uv, 9, 3) + 0.46 * noise(uv, 24, 10);
        let stain = noise(uv, 64, 14) + 0.55 * noise(uv, 133, 38);
        let fibre = noise(uv, 247, 74);
        let fleck = noise(uv, 458, 345);
        let [light, _, _, rough] = grain.detail[y * n + x];
        // On an outer flake, U is centred on the time spent exposed to
        // the elements. Leave a wrap margin at either side of the chart.
        let age = uv[0].min((1. - uv[0]) * 7.);
        let new = ((age - 0.23) * 1.93).clamp(0., 1.);
        let moss = ((0.32 - age) * 3.6).clamp(0., 1.);
        let (warm, tone, roughness, depth) = match kind {
            Surface::OuterBark => (
                0.029 + 0.667 * new + 0.249 * (1. - skin.age),
                118. - 17. * moss,
                202.,
                0.93,
            ),
            Surface::Bole => (0.988 - 0.53 * skin.age, 108., 162., 0.93),
            Surface::Root => (0.29 - 0.142 * skin.age, 90., 204., 1.2),
            Surface::Limb => (0.89 - 0.29 * skin.age, 103., 181., 0.92),
            _ => unreachable!(),
        };
        let rust = (warm + 0.176 * weather + 0.116 * stain - 0.038 * fibre).clamp(0., 1.);
        let value = tone
            + 14. * weather
            + 12. * stain
            + 4. * fibre
            + 6. * fleck
            + 1.29 * light
            + depth * (30. * skin.edge - 43. * skin.recess)
            - 7. * skin.age;
        orm.push([
            (248. - depth * 69. * skin.recess) as u8,
            (roughness + 19. * skin.age + 7. * weather + 4. * fleck + rough * 0.72) as u8,
            0,
            255,
        ]);
        relief.push(depth * skin.height + 0.034 * fibre + 0.024 * fleck + 0.015 * stain);
        pixel([
            value * (1.034 + 0.437 * rust),
            value * (1. - 0.094 * rust),
            value * (0.979 - 0.348 * rust),
        ])
    });
    let mut normal = bark::relief(n, &relief);
    for (p, &[_, u, v, _]) in normal.pixels.iter_mut().zip(&grain.detail) {
        // The scan's +Y points up the image, our chart's +V goes down.
        let [x, y, z, _] = p.map(|c| f32::from(c) - 127.5);
        let values = [x + u * 0.81, y - v * 0.81, z];
        let scale = 127.5 / values.iter().map(|x| x * x).sum::<f32>().sqrt();
        for i in 0..3 {
            p[i] = (127.5 + scale * values[i]).round() as u8;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_adds_grain_without_setting_the_palette_or_the_relief_pattern() {
        let n = 128;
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
        let a = bake(&neutral, Surface::Bole);
        let b = bake(&impulse, Surface::Bole);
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
        let grain = Grain::from_scan(Image::build(n, |_, _| [128; 4]));
        let outer = bake(&grain, Surface::OuterBark);
        let bed = bake(&grain, Surface::Bole);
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
