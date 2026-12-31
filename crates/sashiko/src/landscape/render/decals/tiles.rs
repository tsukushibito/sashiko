//! Small non-repeating patches, not a second terrain splat map. Work in
//! linear light and derive both banks of a crease from the same height.
use super::super::textures::noise;
use super::{
    EDGE,
    Finish::{self, *},
    TAU,
    decal::Texel,
    hash, unit,
};

/// One sample for a non-metallic relief tile. Height is in texels and
/// affects only shading. The albedo is linear, coverage is in 0..=1.
#[derive(Clone, Copy, Default)]
pub struct Pigment {
    pub rgb: [f32; 3],
    pub coverage: f32,
    pub relief: f32,
    pub roughness: f32,
}

fn fade(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn texel(finish: Finish, x: f32, y: f32, key: f32) -> Pigment {
    let n = |a, b| noise(a + key, b - key);
    let drift = n(x * 2.7, y * 2.4);
    let clump = n(x * 8.4, y * 8.) + 0.48 * n(21. * x, 21. * y);
    let sand = n(51. * x, 47. * y);
    let grain = n(109. * x, 96. * y);
    let relief = 0.49 * clump + 0.24 * sand + 0.18 * grain;
    let stone = fade(5.7 * (sand + grain * 0.28 - 0.52));
    let rim = fade(4.7 * (0.94 - x * x - y * y + 0.24 * drift + relief * 0.25));
    match finish {
        Rut => {
            // A broken, burnished furrow, twin cut edges, and sand pressed
            // out of the wheel track. V runs down the road.
            let u = x + 0.15 * n(0., y * 2.1) + 0.046 * clump + 0.018 * sand;
            let cut = fade(9. * (0.37 - u.abs() + 0.042 * drift));
            let edge = fade(10. * (0.13 - (u.abs() - 0.41).abs()));
            let line = n(49. * u, 2.9 * y);
            let groove = fade(4.5 * (line + 0.32 * relief - 0.29));
            let tone = 0.77 - 0.33 * cut - 0.16 * groove + 0.21 * stone + 0.1 * relief;
            Pigment {
                rgb: [tone * 1.11, tone * 0.97, tone * 0.81],
                coverage: fade(4.5 * (0.79 - u.abs() + relief * 0.15))
                    * fade(3.9 * (0.98 - y.abs() + clump * 0.1))
                    * (0.78 + 0.22 * drift + 0.19 * grain),
                relief: relief * 0.6 + edge * 1.8 - cut * 2.7 + stone * 0.54 - groove * 0.46,
                roughness: 0.86 - 0.35 * cut + 0.09 * grain,
            }
        }
        Moss => {
            let colony = 0.48 * drift + relief + 0.33 - 0.45 * (x * x + y * y);
            let fronds = fade(11. * (colony - 0.1));
            let lichen = fade(7. * (0.48 - clump - sand * 0.39)) * fade(8. * (colony + 0.17));
            let tone = 0.82 + 0.38 * sand + 0.26 * grain + 0.17 * drift;
            Pigment {
                rgb: [
                    (0.093 + 0.139 * lichen) * tone,
                    (0.149 + 0.1 * lichen) * tone,
                    (0.037 + 0.09 * lichen) * tone,
                ],
                coverage: rim * (0.95 * fronds + 0.59 * lichen),
                relief: 1.7 * fronds + 0.51 * lichen + 0.65 * sand + 0.51 * grain,
                roughness: 0.83 + 0.12 * grain,
            }
        }
        Seep => {
            // Water leaches iron down a crack. Tall lobes share a head,
            // then break into individual rivulets in the gravity direction.
            let u = x + 0.072 * drift + 0.025 * clump;
            let strands = n(14. * u, 1.4 * y) + 0.43 * n(48. * u, 2. * y);
            let wet = fade(2.1 * (0.46 + 0.32 * strands + 0.15 * y - u.abs() + relief * 0.2));
            let rust = 0.93 - 0.58 * wet + 0.083 * sand;
            Pigment {
                rgb: [rust + 0.16, rust, rust * 0.79],
                coverage: rim * wet,
                relief: 0.68 * strands + 0.27 * grain - 1.4 * wet,
                roughness: 0.72 - 0.39 * wet,
            }
        }
        Silt => {
            let strip = x + 0.17 * n(1., y * 2.) + 0.07 * clump;
            let water = fade(1.6 * (0.52 + strip + 0.16 * relief));
            let trace = fade(7. * (0.15 - (strip + 0.31).abs() + 0.055 * grain));
            let shade = 0.83 - water * 0.54 + 0.13 * sand + 0.15 * stone;
            Pigment {
                rgb: [shade * 0.91, shade, shade * 1.08],
                coverage: rim * (0.68 + 0.32 * water + 0.23 * clump),
                relief: stone * 1.2 + trace + 0.5 * relief,
                roughness: 0.83 - 0.63 * water + 0.19 * stone,
            }
        }
        Litter => Pigment {
            rgb: [0.097, 0.059, 0.022],
            coverage: rim * fade(3.1 * (clump + drift)) * 0.53,
            relief: 0.84 * relief,
            roughness: 0.92,
        },
    }
}

fn leaves(field: &mut [Pigment], key: u32) {
    for i in 0..79 {
        let seed = hash(key ^ i);
        let (s, c) = (unit(seed) * TAU).sin_cos();
        let x0 = EDGE as f32 * (0.5 + 0.32 * (unit(seed ^ 94) + unit(seed ^ 37) - 1.));
        let y0 = EDGE as f32 * (0.15 + 0.7 * unit(seed ^ 89));
        let length = 5. + 17. * unit(seed ^ 16);
        let width = length * (0.21 + 0.42 * unit(seed ^ 32));
        let hue = unit(seed ^ 97);
        let tone = 0.46 + 0.73 * unit(seed ^ 54);
        let reach = length.ceil() as usize + 1;
        for j in (y0 as usize - reach)..=(y0 as usize + reach) {
            for k in (x0 as usize - reach)..=(x0 as usize + reach) {
                let (x, y) = (k as f32 - x0, j as f32 - y0);
                let t = (c * x - s * y) / length;
                let u = (s * x + c * y) / width + 0.22 * t * t;
                let edge = 1. - t * t;
                let d = edge * (0.92 + 0.19 * t + 0.1 * noise(x, y)) - u.abs();
                if d <= 0. {
                    continue;
                }
                let vein = fade(1. - u.abs() * width * 0.91);
                let dry = fade(1. - d * 5.);
                let value =
                    tone * (0.89 + 0.35 * vein - 0.34 * dry + 0.13 * noise(x * 0.8, y * 0.7));
                field[j * EDGE + k] = Pigment {
                    rgb: [0.36 * value, (0.12 + 0.12 * hue) * value, 0.035 * value],
                    coverage: fade(d * 6.),
                    relief: 1.2 + edge * 0.46 + u.abs() * 1.33 + 0.72 * vein,
                    roughness: 0.68 + 0.23 * hue,
                };
            }
        }
    }
}

fn field(sample: impl Fn(f32, f32) -> Pigment) -> Vec<Pigment> {
    let axis = |i| (i as f32 + 0.5) * (2. / EDGE as f32) - 1.;
    (0..EDGE * EDGE)
        .map(|i| sample(axis(i % EDGE), axis(i / EDGE)))
        .collect()
}

/// Paint a tile in the landscape's resolution. The callback receives
/// normalised coordinates from -1 to 1, with (0, 0) at the stamp centre.
pub fn relief_tile(sample: impl Fn(f32, f32) -> Pigment) -> Vec<Texel> {
    encode(&field(sample))
}

pub(super) fn paint(finish: Finish, variant: u32) -> Vec<Texel> {
    let seed = hash(variant + 97 * finish as u32);
    let mut field = field(|x, y| texel(finish, x, y, unit(seed) * 419.));
    if matches!(finish, Litter) {
        leaves(&mut field, seed);
    }
    encode(&field)
}

fn encode(field: &[Pigment]) -> Vec<Texel> {
    let h = |i: usize| field[i].relief;
    field
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let slope = if (i % EDGE == 0)
                || (i % EDGE == EDGE - 1)
                || !(EDGE..EDGE * (EDGE - 1)).contains(&i)
            {
                [0., 0.]
            } else {
                [h(i - 1) - h(i + 1), h(i - EDGE) - h(i + EDGE)]
            };
            let len = (4. + slope[0].powi(2) + slope[1].powi(2)).sqrt();
            Texel::new(p.rgb, p.coverage, slope.map(|x| x / len), p.roughness, 0.)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_height_gradients_tilt_the_normal_downhill() {
        let tile = relief_tile(|x, y| Pigment {
            rgb: [0.25; 3],
            coverage: 1.,
            relief: (x - y) * 64.,
            roughness: 0.44,
        });
        let t = tile[EDGE * EDGE / 2 + EDGE / 2];
        assert_eq!(t.color, [128, 128, 128, 255]);
        assert!(t.surface[0] < 128 && t.surface[1] > 128);
        assert_eq!(t.surface[2..], [112, 0]);
    }

    #[test]
    fn each_finish_has_irregular_edges_relief_and_roughness() {
        for finish in Finish::ALL {
            let tile = paint(finish, 1);
            assert_eq!(tile.len(), EDGE * EDGE);
            let mut count = 0;
            let mut roughness = [255, 0];
            let mut tilted = false;
            for t in tile.iter().filter(|t| t.color[3] > 50) {
                count += 1;
                tilted |= t.surface[..2] != [128, 128];
                roughness[0] = roughness[0].min(t.surface[2]);
                roughness[1] = roughness[1].max(t.surface[2]);
                assert_eq!(t.surface[3], 0);
            }
            assert!((50..tile.len() * 9 / 10).contains(&count));
            assert!(tilted && roughness[1] > roughness[0]);
        }
    }
}
