//! Small non-repeating patches, not a second terrain splat map. Work in
//! linear light and derive both banks of a crease from the same height.
use super::super::textures::noise;
use super::{
    EDGE,
    Finish::{self, *},
    TAU,
    decal::{Projector, Texel},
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
        Litter => {
            let value = 0.77 + 0.25 * grain + 0.32 * sand + 0.19 * drift;
            Pigment {
                rgb: [0.074 * value, 0.042 * value, 0.024 * value],
                coverage: rim * fade(2.7 * (clump + 0.53 * drift + 0.26)) * 0.69,
                relief: 1.14 * relief,
                roughness: 0.89 + 0.09 * grain,
            }
        }
        Socket => {
            let r = x.hypot(y) + 0.084 * clump + 0.064 * sand + 0.09 * drift;
            let dent = fade((0.71 - r) * 4.9);
            let ridge = fade((0.14 - (r - 0.54).abs()) * 7.);
            let fleck = fade((n(24. * x, 23. * y) + 0.35 * sand - 0.48) * 4.);
            let tone = 0.83 - 0.56 * dent + 0.21 * stone + 0.16 * grain + 0.17 * fleck;
            Pigment {
                rgb: [tone * 1.06, tone, tone * 0.91],
                coverage: rim * fade((0.94 - r) * 2.9),
                relief: 0.42 * sand + 0.28 * grain + 0.8 * ridge + 0.74 * stone + 0.61 * fleck
                    - 1.64 * dent,
                roughness: 0.86 - 0.18 * dent + 0.08 * grain,
            }
        }
        // Low mats between loose soil and the scattered shoots. Leave
        // bare pockets and fine gaps where gravel can show through.
        Carpet => {
            let pocket = 0.67 * drift + 0.71 * clump + 0.28 * sand + 0.21 * grain + 0.11
                - 0.32 * (x * x + y * y);
            let patch = fade(4.8 * (pocket + 0.15));
            let shoots = fade(3.9 * (pocket + 0.44 * grain));
            let shade = 0.82 + 0.36 * sand + 0.31 * grain + 0.21 * drift;
            Pigment {
                rgb: [
                    (0.052 + 0.027 * shoots) * shade,
                    (0.060 + 0.046 * shoots) * shade,
                    (0.019 + 0.011 * shoots) * shade,
                ],
                coverage: rim * patch * (0.65 + 0.30 * shoots),
                relief: patch * 0.82 + 0.53 * shoots + 0.43 * grain + 0.62 * sand,
                roughness: 0.86 + 0.09 * grain,
            }
        }
    }
}

// Decomposing scraps lie against the soil. Whole leaves above them
// use individual curled, shadow-casting meshes with a cut-out silhouette.
fn fragments(field: &mut [Pigment], key: u32) {
    for i in 0..470 {
        let seed = hash(key ^ i);
        let (s, c) = (unit(seed) * TAU).sin_cos();
        let x0 = EDGE as f32 * (0.5 + 0.37 * (unit(seed ^ 94) + unit(seed ^ 37) - 1.));
        let y0 = EDGE as f32 * (0.5 + 0.39 * (unit(seed ^ 89) + unit(seed ^ 97) - 1.));
        let twig = i % 6 == 0;
        let length = if twig {
            5. + 14. * unit(seed ^ 8)
        } else {
            1.6 + 11.2 * unit(seed ^ 8).powi(2)
        };
        let width = if twig {
            0.74
        } else {
            length * (0.19 + 0.38 * unit(seed ^ 32))
        };
        let tone = 0.25 + 0.86 * unit(seed ^ 54);
        let tint = match (twig, i % 4) {
            (true, _) => [0.136, 0.077, 0.039],
            (_, 0) => [0.31, 0.172, 0.057],
            (_, 1) => [0.11, 0.062, 0.041],
            (_, 2) => [0.23, 0.107, 0.053],
            _ => [0.203, 0.153, 0.083],
        };
        let reach = length.ceil() as usize + 2;
        for j in (y0 as usize - reach)..=(y0 as usize + reach) {
            for k in (x0 as usize - reach)..=(x0 as usize + reach) {
                let (x, y) = (k as f32 - x0, j as f32 - y0);
                let t = (c * x - s * y) / length;
                let u = (s * x + c * y) / width + 0.42 * t * t;
                let d = 1. - t * t - u.abs() + 0.26 * noise(x, y);
                if d <= 0. {
                    continue;
                }
                let crust =
                    0.78 + 0.31 * noise(x * 0.52, y * 0.66) + 0.32 * fade(1. - u.abs() * width);
                let value = tone * crust;
                let p = &mut field[j * EDGE + k];
                let mask = fade(d * 4.);
                p.coverage = p.coverage.max(0.93 * mask);
                p.rgb = tint.map(|c| c * value);
                p.relief += mask * (0.69 + 0.62 * value);
                p.roughness = 0.67 + 0.21 * mask;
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

// Resolve once at preparation, before the game appends its own tiles.
// A scene of footpaths pays for no wheel decals. Keep the original
// finish and variant as the paint seed, regardless of atlas position.
pub(super) fn paint_used(marks: &mut [Projector]) -> Vec<Vec<Texel>> {
    let mut tiles = Vec::new();
    let mut slots = [None; Finish::ALL.len() * Finish::VARIANTS];
    for mark in marks {
        let key = usize::from(mark.tile);
        mark.tile = *slots[key].get_or_insert_with(|| {
            let index = tiles.len() as u8;
            let finish = Finish::ALL[key / Finish::VARIANTS];
            tiles.push(paint(finish, (key % Finish::VARIANTS) as u32));
            index
        });
    }
    tiles
}

fn paint(finish: Finish, variant: u32) -> Vec<Texel> {
    let seed = hash(variant + 97 * finish as u32);
    let mut field = field(|x, y| texel(finish, x, y, unit(seed) * 419.));
    if matches!(finish, Litter) {
        fragments(&mut field, seed);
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
    fn unused_finishes_cost_no_tiles_and_variants_survive_compaction() {
        assert!(paint_used(&mut []).is_empty());
        let mut marks = [Socket.tile(2), Litter.tile(1), Socket.tile(2)].map(|tile| Projector {
            tile,
            ..Default::default()
        });
        let tiles = paint_used(&mut marks);
        assert_eq!(tiles.len(), 2);
        assert_eq!(marks.map(|m| m.tile), [0, 1, 0]);
        for (tile, (finish, variant)) in tiles.iter().zip([(Socket, 2), (Litter, 1)]) {
            let expected = paint(finish, variant);
            assert_eq!(tile.len(), expected.len());
            for (out, src) in tile.iter().zip(expected) {
                assert_eq!((out.color, out.surface), (src.color, src.surface));
            }
        }
    }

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
