mod lamina;
use super::*;
use sashiko_vegetation::cooked::woodland::TIP_COLUMN;
type Point = [f32; 2];
const SIDE: usize = TreeMap::Twigs.side() / CELLS;
const N: usize = SIDE * 2;
fn offset([x, y]: Point, angle: f32, r: f32) -> Point {
    [x + angle.sin() * r, y - angle.cos() * r]
}
fn between(a: Point, b: Point, t: f32) -> Point {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[derive(Clone, Copy, Default)]
struct Sample {
    color: [u8; 3],
    detail: [u8; 4],
}
struct Tile {
    species: Species,
    pixels: Vec<Sample>,
    compound: bool,
    transmission: f32,
    tone: f32,
}
impl Tile {
    /// Evaluate in a shoot-local frame. Pixel centres and the gutter
    /// are identical for opacity, tint, transmission and micro-normal.
    fn paint(
        &mut self,
        a: Point,
        b: Point,
        r: f32,
        shade: impl Fn(f32, f32, u64) -> Option<Sample>,
    ) {
        let n = N as f32;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        if length < 1e-6 {
            return;
        }
        let bounds = |i: usize| {
            let x = (n * (a[i].min(b[i]) - r * 1.6)).floor().max(5.) as usize;
            let y = (n * (a[i].max(b[i]) + r * 1.6)).ceil().min(n - 5.) as usize;
            x..y
        };
        let cols = bounds(0);
        for y in bounds(1) {
            for x in cols.clone() {
                let u = (x as f32 + 0.5) / n - a[0];
                let v = (y as f32 + 0.5) / n - a[1];
                let t = (dx * u + dy * v) / (length * length);
                if !(0.0..=1.).contains(&t) {
                    continue;
                }
                let s = (dx * v - dy * u) / (length * r);
                let i = y * N + x;
                if let Some(sample) = shade(t, s, i as u64) {
                    self.pixels[i] = sample;
                }
            }
        }
    }
    fn stem(&mut self, a: Point, b: Point, r: f32) {
        let r = r.max(0.00185);
        // Bark darkens and greys on the thicker wood. Keep the youngest
        // petioles green and orient the rounded cross-section in UV space.
        let cedar = self.species == Species::Sugi;
        let woody = ((r - 0.0018) / 0.0058).clamp(0., 1.);
        let age = (woody * 0.69 + 0.38 * a[1]).clamp(0., 1.);
        let [x, y] = [b[0] - a[0], b[1] - a[1]];
        let inv = x.hypot(y).max(1e-6).recip();
        let base = if cedar {
            [48., 45., 23.]
        } else {
            [67., 64., 29.]
        };
        let old = if cedar {
            [43., 33., 26.]
        } else {
            [63., 48., 32.]
        };
        let tint = 0.69 + 0.26 * self.tone;
        self.paint(a, b, r, |t, s, i| {
            let side = s / (1. - t * 0.66);
            if side.abs() > 1. {
                return None;
            }
            let seed = unit(i, 799);
            let grit = (seed - 0.5) * 11.;
            let lenticel = if seed > 0.968 { woody * 30. } else { 0. };
            let l = t * 5. - side.abs() * 10. + grit + lenticel;
            let slope = side * 102. + grit;
            Some(Sample {
                color: std::array::from_fn(|j| {
                    tone((base[j] + (old[j] - base[j]) * age) * tint + l)
                }),
                detail: [
                    tone(128. - y * inv * slope),
                    tone(128. + x * inv * slope),
                    tone(181. + grit),
                    tone(9. + grit - age * 3.),
                ],
            })
        });
    }
    fn leaf(&mut self, p: Point, angle: f32, len: f32, key: u64, shoot: Point) {
        let species = self.species;
        let rand = |j| unit(key, j);
        let t = rand(1);
        let cedar = species == Species::Sugi;
        let (color, aspect, trans) = match species {
            Species::Konara => ([49. + t * 52., 82. + t * 48., 34. + t * 5.], 0.24, 103.),
            Species::Arakashi => ([32. + t * 31., 63. + t * 31., 30. + t * 10.], 0.194, 71.),
            Species::Sugi => ([40. + t * 28., 75. + t * 39., 42. + t * 14.], 0.122, 63.),
            Species::Yamatsutsuji => ([49. + t * 31., 84. + t * 28., 33. + t * 14.], 0.254, 80.),
        };
        let trans = trans * self.transmission;
        let (sin, cos) = angle.sin_cos();
        let width = if self.compound {
            0.52 + 0.61 * rand(2)
        } else {
            0.835 + 0.26 * rand(2)
        };
        let radius = (len * aspect * width).max(0.0017);
        let petiole = if cedar { 0. } else { 0.055 };
        let start = offset(p, angle, len * petiole);
        if !cedar {
            self.stem(p, start, if self.compound { 0.0018 } else { 0.014 });
        }
        // Older rosettes under the outer shoots are deeper green.
        // Variation is correlated within the shoot, not with sun direction.
        let flush = if self.compound {
            (1. - p[1]).clamp(0., 1.)
        } else {
            0.62
        };
        let k = self.tone * (0.67 + 0.44 * rand(3)) * (0.80 + 0.40 * flush);
        let end = offset(p, angle, len);
        let skew = if cedar { 0. } else { 0.56 * (rand(4) - 0.5) };
        let bend = (if cedar || self.compound { 1.20 } else { 0.52 }) * (rand(5) - 0.5);
        let slant = (if cedar || self.compound { 0.94 } else { 0.43 }) * (rand(6) - 0.5);
        let blade = lamina::Blade::grow(species, key);
        let damaged = !cedar && (rand(8) > 0.90 || (!self.compound && rand(18) > 0.78));
        let bite = (if rand(10) < 0.5 { -1. } else { 1. }) * (0.77 + 0.19 * rand(11));
        let spot = 0.49 + 0.32 * rand(15);
        let nibbled = 0.11 + 0.15 * rand(16);
        let fine = !self.compound && !cedar;
        let aging = rand(52);
        let dry = rand(90) > 0.81;
        let seed = std::f32::consts::TAU * rand(60);
        self.paint(start, end, radius, |t, s, k0| {
            let x = s - skew * (t * (1. - t) * 4.);
            let abs = x.abs();
            let lamina::Local {
                edge,
                vein,
                ridge: rib,
                relief,
            } = blade.sample(t, x)?;
            let wound = (x - bite).hypot((t - spot) * 3.7);
            let scar = if damaged {
                ((nibbled + 0.045 - wound) * 19.).clamp(0., 1.)
            } else {
                0.
            };
            if damaged && wound < nibbled * (0.94 + 0.10 * (x * 43. + t * 62.).sin()) {
                return None;
            }
            let branch = vein.sin();
            let fleck = (t * 51. + x * 9.).sin() * (x * 17. - t * 13.).cos();
            let rim = (1. - edge * 12.).clamp(0., 1.);
            let dye = scar * 42. + rim * 6.;
            // Between the lateral veins a fine network of smaller veins
            // carries a quieter variation in reflectance and relief.
            let (traces, roll, stain) = if fine {
                let taper = (1. - t).sqrt();
                let warp = (26. * x + 14. * t + seed).sin();
                let (axis, wave) = (3.15 * vein + 6.3 * x + warp + seed).sin_cos();
                let (capillary, bump) =
                    (41. * x + 0.66 * branch + 12. * t + 0.78 * axis + seed).sin_cos();
                let network =
                    (1. - capillary.abs() * 2.3).max(0.) + (1. - axis.abs() * 2.6).max(0.);
                let traces = network * (0.82 - rib * 0.61) + (0.28 * warp + 0.17 * wave) * taper;
                let loss = if dry {
                    (aging * 2.8 + t.powi(3) * 0.77 + fleck * 0.25 + rim * 0.43 - 2.2).clamp(0., 1.)
                } else {
                    0.
                };
                (traces, 0.033 * (bump + wave), loss)
            } else {
                (0., 0., 0.)
            };
            let dye = dye + stain * 37.;
            let mottling = (unit(k0, key) - 0.5) * 10. + fleck * 2.7 + traces * 10.;
            let shade = 0.68 + 0.32 * t + 0.032 * relief + 0.058 * x;
            let [r, g, b] = color.map(|c| c * k * shade + mottling);
            let dx = slant + roll + x * 0.40 - relief * x.signum()
                + 0.20 * x.signum() * (1. - abs * 6.).max(0.);
            let dy = bend - roll + (t - 0.5) * 0.52 + relief + rib * 0.071 + fleck * 0.041;
            let ao = (0.355 + 0.34 * t + 0.32 * flush - 0.08 * abs
                + if cedar { 0.132 } else { 0. })
            .clamp(0.19, 1.)
                * 255.;
            Some(Sample {
                color: [
                    tone(r + rib * 56. + dye),
                    tone(g + rib * 36. - 0.62 * dye),
                    tone(b + rib * 19.),
                ],
                detail: [
                    tone(128. + 113. * (dx * cos + dy * sin + shoot[0])),
                    tone(128. + 113. * (dx * sin - dy * cos + shoot[1])),
                    tone(ao),
                    tone(trans - rib * 55.),
                ],
            })
        });
    }

    /// View along a group of laterals. UV has the aspect ratio of the
    /// last 20 cm of a twig, so a needle spans much farther across it.
    fn spur(&mut self, id: usize) {
        // Tile 2 is the inner spray behind the surviving individual
        // needles. Tile 3 carries the entire spiral at the next scale.
        let core = id % 4 == 2;
        let hue = self.tone * if core { 1.03 } else { 1.18 };
        let seed = id as u64 * 399;
        self.paint(
            [0.5, 0.99],
            [0.5, 0.046],
            if core { 0.037 } else { 0.063 },
            |t, s, _| {
                if s.abs() > 1. - 0.69 * t {
                    return None;
                }
                let k = hue * (0.48 + 0.31 * t + 0.19 * (1. - s.abs()));
                Some(Sample {
                    color: [tone(56. * k), tone(93. * k), tone(46. * k)],
                    detail: [tone(128. + 103. * s), 135, 112, 42],
                })
            },
        );
        // Retain air between consecutive awls even after filtering.
        // Their radial projected span follows their position on the
        // growth spiral. Avoid a solid green margin along the stem.
        let count = if core { 118 } else { 172 };
        for i in 0..count as u64 {
            let key = seed + i * 596;
            let row = (i as f32 + 0.28 + 0.38 * unit(key, 4)) / count as f32;
            let t = 0.014 + 0.932 * row;
            let side = (i as f32 * 2.399_963_1 + id as f32).sin();
            let a = [0.5 + 0.023 * side, 0.995 - 0.87 * t];
            let reach = if core {
                (0.24 + 0.21 * unit(key, 1)) * (1. - 0.52 * t * t)
            } else {
                (0.325 + 0.142 * unit(key, 1)) * (1. - 0.46 * t * t)
            };
            let b = [
                0.5 + reach * side,
                a[1] - 0.067 - 0.024 * t - 0.036 * unit(key, 2),
            ];
            let base = hue * (0.735 + 0.38 * t) * (0.72 + 0.44 * unit(key, 5));
            self.paint(
                a,
                b,
                if core { 0.008 } else { 0.0083 } + 0.006 * unit(key, 3),
                |q, s, _| {
                    let taper = (1. - q).powf(if core { 0.72 } else { 0.48 });
                    if s.abs() > taper {
                        return None;
                    }
                    let k = base * (0.83 + 0.53 * q + 0.26 * (1. - s.abs()));
                    Some(Sample {
                        color: [
                            tone((51. + t * 20.) * k),
                            tone((73. + t * 42.) * k),
                            tone((39. + t * 17.) * k),
                        ],
                        detail: [
                            tone(128. + 65. * side + 27. * s),
                            tone(80. + 57. * q),
                            tone(133. + 100. * q),
                            57,
                        ],
                    })
                },
            );
        }
    }
    fn shoot(&mut self, a: Point, b: Point, size: f32, key: u64) {
        let angle = (b[0] - a[0]).atan2(a[1] - b[1]);
        let cedar = self.species == Species::Sugi;
        self.stem(a, b, if cedar { 0.0031 } else { 0.0029 });
        // A lateral is crowned at its axis and fans out towards the tip.
        // Retain this scale of relief as the detail mip loses individual
        // leaf veins. The frame is local to the shoot, not the light.
        let (sin, cos) = angle.sin_cos();
        let pitch = (unit(key, 31) - 0.5) * 1.07;
        let roll = (unit(key, 48) - 0.5) * 0.99;
        let slope = |t: f32, side: f32| {
            let along = pitch + 0.73 * (t - 0.35);
            let across = roll + side * (0.41 - 0.14 * t);
            [across * cos + along * sin, across * sin - along * cos]
        };
        let count = if cedar { 32 } else { 7 };
        for i in 0..count {
            let k = key + 593 * i;
            let t = (i as f32 + 0.4) / count as f32;
            let dir = if i % 2 == 0 { 1. } else { -1. };
            let az = angle + dir * (0.79 + unit(k, 18) * 0.94 - 0.50 * t);
            let a = between(a, b, t);
            let l = size * (0.53 + 0.76 * unit(k, 33)) * (1.1 - 0.28 * t);
            self.leaf(a, az, l, k, slope(t, dir));
        }
        self.leaf(b, angle, size * 0.87, key + 193, slope(1., 0.));
    }
    // A short central leader and alternating laterals. Direct the outer
    // blades across the shoot so they still read as broad leaves, without
    // clipping a tip at the three edges of the triangle.
    fn terminal(&mut self, id: usize) {
        let seed = 37 + 729 * id as u64;
        let jitter = |i| unit(seed, i);
        let base = [0.5, 0.94];
        let apex = [0.45 + 0.10 * jitter(1), 0.26];
        self.stem(base, apex, 0.0058);
        self.leaf(apex, jitter(2) * 0.54 - 0.27, 0.22, seed + 40, [0.; 2]);
        for i in 0..5 {
            let k = 83 * i + 3;
            let side = if (i + id as u64).is_multiple_of(2) {
                1.
            } else {
                -1.
            };
            let node = between(base, apex, 0.23 + 0.135 * i as f32);
            let tip = [
                0.5 + side * (0.064 + 0.037 * i as f32 + 0.04 * jitter(k + 1)),
                node[1] - (0.16 + 0.059 * jitter(k)),
            ];
            self.stem(node, tip, 0.0038);
            for (n, direction) in [-0.46, 0.99, 0.28].into_iter().enumerate() {
                let key = k + n as u64 * 19;
                let p = between(node, tip, 0.30 + 0.34 * n as f32);
                let angle = side * (direction + (jitter(key + 3) - 0.5) * 0.53);
                let (dx, dy) = angle.sin_cos();
                // Horizontal clearance shrinks by dx and grows by dy/2
                // along the blade. Allow room for its midrib and margin.
                let room = 0.5 * (1. - p[1]) - (p[0] - 0.5).abs() - 0.034;
                let span = (0.182 + 0.069 * jitter(key + 9))
                    .min((p[1] - 0.044) / dy)
                    .min(room / (dx.abs() - 0.5 * dy + 0.107).max(0.05));
                let roll = (jitter(key + 34) - 0.5) * 0.66;
                self.leaf(
                    p,
                    angle,
                    span,
                    seed + key,
                    [roll, 0.28 * (jitter(key + 23) - 0.5)],
                );
            }
        }
    }
    fn fan(&mut self, id: usize) {
        if id % CELLS >= TIP_COLUMN {
            return self.terminal(id);
        }
        // The large fans appear only in distant, paired crown lobes.
        let count: u64 = 20;
        let seed = 1489 * id as u64 + 271;
        let u = |k| unit(seed, k);
        let bend = 0.19 * (u(411) - 0.5);
        let hue = self.tone;
        let height = 0.813;
        let spine = |t: f32| [0.5 + bend * t * (1. - t) * 3., 0.94 - height * t];
        for j in 0..13 {
            let t = j as f32 / 13.;
            self.stem(spine(t), spine(t + 1. / 13.), 0.0064 - 0.0041 * t);
        }
        for j in 0..count {
            let k = 71 * j + 25;
            let t = (j as f32 + 0.32 + u(k) * 0.67) / (count + 1) as f32;
            let sign = if (j + id as u64).is_multiple_of(2) {
                1.
            } else {
                -1.
            };
            let a = spine(t);
            let y = a[1] - 0.043 - 0.126 * u(k + 2) * (1. - t);
            let arc = (1. - (2.36 * y - 1.13).powi(2)).clamp(0., 1.).sqrt();
            let reach = 0.158 + 0.241 * u(k + 3);
            let b = [0.5 + sign * arc * reach, y];
            let size = 0.063 + 0.025 * (1. - t);
            self.tone = hue * (0.423 + 1.078 * u(k + 4));
            let pivot = between(a, b, 0.38 + 0.37 * u(k + 6));
            self.shoot(a, b, size, seed * 118 + k);
            for n in 0..2 {
                let key = seed * 529 + k + n * 7;
                let side = if n == 1 { -1. } else { 1. };
                let x = pivot[0] + sign * (0.021 + unit(key, 1) * 0.104);
                let y = pivot[1] - side * (0.049 + unit(key, 2) * 0.112);
                // A tapered group of terminal leaves. Redirect the
                // shoot, keeping the complete leaves across its end.
                let r = (x - 0.50).hypot(y - 0.48);
                let edge = 0.385;
                let f = (edge - 0.054 * unit(key, 4)) / r.max(0.01);
                let tip = between([0.5, 0.48], [x, y], f.min(1.));
                self.shoot(pivot, tip, size * (0.78 + 0.23 * unit(key, 3)), key + 59);
            }
        }
        self.tone = hue;
        self.shoot(spine(0.74), spine(1.), 0.066, seed * 51);
    }
    fn draw(&mut self, id: usize) {
        if self.species != Species::Sugi {
            return self.fan(id);
        }
        // Narrow spurs curve away from the stem and rise towards the sun.
        let seed = 189 * id as u64 + 813;
        let u = |k| unit(seed, k);
        let hue = self.tone * 1.022;
        let spine = |t: f32| {
            [
                0.5 + (u(53) - 0.5) * 0.098 * (t * 4.7).sin() * (1. - t),
                0.972 - 0.86 * t,
            ]
        };
        let count = 22;
        for i in 0..count {
            let t = i as f32 / count as f32;
            self.stem(
                spine(t),
                spine((i + 1) as f32 / count as f32),
                0.006 - 0.004 * t,
            );
        }
        for i in 0..count {
            let k = i as u64 * 73 + 179;
            let dir = if (i + id).is_multiple_of(2) { 1. } else { -1. };
            let t = 0.021 + 0.90 * (i as f32 + u(k) * 0.92) / count as f32;
            let a = spine(t);
            let y = (a[1] - (0.052 + u(k + 9) * 0.20) * (1. - 0.71 * t)).max(0.091);
            let reach = (0.382 - 0.178 * t - 0.125 * t * t) * (0.45 + u(k + 1) * 0.55);
            let b = [0.5 + dir * reach, y];
            let size = 0.017 + 0.028 * (1. - t);
            self.tone = hue * (0.453 + u(k + 2) * 1.014);
            self.shoot(a, b, size, seed * 477 + k);
            for j in 0..3 {
                let h = 0.18 + 0.27 * j as f32;
                let c = between(a, b, h);
                let fork = k + 18 * j;
                let spread = (0.041 + 0.11 * u(fork + 3)) * (1. - 0.71 * t);
                let up = if j % 2 == 0 { 1. } else { -0.40 };
                let y = (c[1] - up * spread).clamp(0.089, 0.902);
                let x = ((c[0] - 0.5) * dir + spread * (0.64 + u(fork + 4) * 0.54))
                    .min((0.38 - 0.17 * t - 0.10 * t * t) * (0.77 + 0.23 * u(fork + 6)));
                let d = [0.5 + dir * x, y];
                self.shoot(c, d, size * 0.88, seed * 1609 + fork);
            }
        }
        self.tone = hue;
        self.shoot(spine(0.56), spine(1.), 0.034, seed * 103);
    }
}

pub(super) fn atlas(species: Species) -> (Pixels, Pixels) {
    let n = TreeMap::Twigs.side();
    let mut color = vec![[85, 112, 41, 0]; n * n];
    let mut detail = vec![[128, 128, 255, 0]; n * n / 4];
    let mut tile = Tile {
        species,
        pixels: vec![Sample::default(); N * N],
        compound: false,
        transmission: 1.,
        tone: 1.,
    };
    for id in 0..CELLS * CELLS {
        tile.pixels.fill(Sample::default());
        tile.compound = id >= 8;
        let shade = id % 8 < 4;
        tile.tone = if tile.compound {
            if shade { 0.62 } else { 1.03 }
        } else if shade {
            0.659
        } else {
            1.015
        } + 0.085 * unit(id as u64, 617);
        // Shade-grown cedar sprays remain dark even when sun reaches the
        // underside of a branch. Apply the same pigment to real needles.
        tile.tone *= match species {
            Species::Sugi => 0.741,
            Species::Konara => {
                if shade {
                    0.875
                } else {
                    0.94
                }
            }
            Species::Arakashi => {
                if shade {
                    0.90
                } else {
                    0.945
                }
            }
            Species::Yamatsutsuji => 0.963,
        };
        if tile.compound {
            // Match the energy of the finer leaf population after the
            // downsampled twigs and their occlusion share a texel.
            let tip = id % CELLS >= TIP_COLUMN;
            // One coarse sheet resolves a population of backlit blades.
            // Keep its transmitted energy independent of light direction.
            tile.transmission = match species {
                Species::Sugi => 1.65,
                _ if tip => 1.,
                _ => 1.64,
            };
            tile.tone *= match species {
                Species::Sugi => 1.665,
                Species::Konara => {
                    if tip {
                        1.116
                    } else {
                        1.175
                    }
                }
                Species::Arakashi => {
                    if tip {
                        1.096
                    } else {
                        1.239
                    }
                }
                Species::Yamatsutsuji => {
                    if tip {
                        1.046
                    } else {
                        1.159
                    }
                }
            };
        }
        if id < 8 && id % 4 >= 2 && species == Species::Sugi {
            tile.spur(id);
        } else if id < 8 && species == Species::Sugi {
            // Needles already taper to a point in object space. Their
            // surface only supplies pigment and cylindrical relief.
            let k = tile.tone * if id % 2 == 0 { 1. } else { 0.85 };
            for y in 0..N {
                for x in 0..N {
                    // A single needle stretches over twelve texels, not a
                    // whole cell. Even a subpixel needle then sees its own
                    // opaque core instead of the mip of the complete atlas.
                    let t = ((0.625 - y as f32 / N as f32) * 4.).clamp(0., 1.);
                    let s = ((x as f32 / N as f32 - 0.5) * (2. / 0.046875)).clamp(-1., 1.);
                    let spiral = t * 28. + s * 0.73;
                    let edge = (spiral - spiral.round()).abs() * 2.;
                    let ray = (0.86 + 0.54 * t) * k * (0.78 + 0.30 * edge);
                    tile.pixels[x + y * N] = Sample {
                        color: [
                            tone((53. + t * 26.) * ray),
                            tone((80. + t * 49.) * ray),
                            tone((48. + t * 16.) * ray),
                        ],
                        detail: [
                            tone(128. + 90. * s),
                            tone(147. - 38. * t - 44. * edge),
                            tone(160. + 77. * t),
                            56,
                        ],
                    };
                }
            }
        } else if id < 8 {
            tile.leaf([0.5, ATTACH + 0.01], 0., 0.94, 955 + id as u64, [0.; 2]);
        } else {
            tile.draw(id);
        }
        let left = id % CELLS * SIDE;
        let top = id / CELLS * SIDE;
        for y in 0..SIDE {
            for x in 0..SIDE {
                let mut c = [0u32; 3];
                let mut d = [0u32; 4];
                let mut count = 0;
                for j in 0..2 {
                    for k in 0..2 {
                        let p = tile.pixels[(y * 2 + j) * N + x * 2 + k];
                        if p.detail[2] == 0 {
                            continue;
                        }
                        for (a, b) in c.iter_mut().zip(p.color) {
                            *a += u32::from(b);
                        }
                        for (a, b) in d.iter_mut().zip(p.detail) {
                            *a += u32::from(b);
                        }
                        count += 1;
                    }
                }
                let (i, j) = (left + x, top + y);
                if count != 0 {
                    let [r, g, b] = c.map(|v| (v / count) as u8);
                    color[j * n + i] = [r, g, b, (count * 255 / 4) as u8];
                }
                if x % 2 == 0 && y % 2 == 0 {
                    for l in 0..4 {
                        for k in 0..4 {
                            if k < 2 && l < 2 {
                                continue;
                            }
                            let p = tile.pixels[(y * 2 + l) * N + x * 2 + k];
                            if p.detail[2] == 0 {
                                continue;
                            }
                            for (a, b) in d.iter_mut().zip(p.detail) {
                                *a += u32::from(b);
                            }
                            count += 1;
                        }
                    }
                    if count != 0 {
                        detail[j / 2 * n / 2 + i / 2] = d.map(|v| (v / count) as u8);
                    }
                }
            }
        }
    }
    // Extend the central woody foot, away from the four corners of
    // the sheet. An opaque corner can outline an entire lobe.
    for j in 245..251 {
        for i in 125..131 {
            color[(n / 2 + j) * n + i] = [67, 54, 37, 255];
            detail[(n / 4 + j / 2) * (n / 2) + i / 2] = [128, 128, 146, 0];
        }
    }
    (color, detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_blades_fit_the_triangle_in_each_atlas_cell() {
        let mut tile = Tile {
            species: Species::Konara,
            pixels: vec![Sample::default(); N * N],
            compound: true,
            transmission: 1.,
            tone: 1.,
        };
        for species in [Species::Konara, Species::Arakashi, Species::Yamatsutsuji] {
            tile.species = species;
            for id in [10, 11, 14, 15] {
                tile.pixels.fill(Sample::default());
                tile.draw(id);
                let mut covered = 0;
                for (i, pixel) in tile.pixels.iter().enumerate() {
                    if pixel.detail[2] == 0 {
                        continue;
                    }
                    let u = (i % N) as f32 + 0.5;
                    let v = (i / N) as f32 + 0.5;
                    let margin = 0.5 * (0.995 * N as f32 - v) - (u - 0.5 * N as f32).abs();
                    assert!(
                        margin > 0. && v > 0.005 * N as f32,
                        "{species:?} tile {id}: ({u}, {v}) clips a leaf"
                    );
                    covered += 1;
                }
                // Leave air around the branches but keep a readable silhouette.
                let ratio = covered as f32 / (N * N) as f32;
                assert!(
                    (0.09..0.23).contains(&ratio),
                    "{species:?} tile {id}: {ratio}"
                );
            }
        }
    }
}
