//! Dimensions include the bearing length buried in the dirt at both ends.
//! Lay every tread on the survey datum, keeping tool marks out of the motor.
use super::*;
use BlockFinish::{CrossPlank, Fieldstone, ForkedPost, Log, SplitPlank};

// Keep neighbouring and opposed forks distinct, even across the centre.
// The last nine profiles are the hewn sills. Their sockets follow the
// surveyed post positions, including the irregular spacing on each bank.
const NEAR: [u8; 7] = [0, 5, 2, 7, 1, 4, 3];
const FAR: [u8; 7] = [6, 1, 4, 3, 0, 2, 5];
const HILL: [u8; 7] = [2, 7, 5, 1, 6, 0, 4];

impl Site<'_> {
    pub(super) fn bridge(&mut self) {
        // The thinner, recessed lining under the planks closes the joints
        // to light and driving rain, without hiding the individual ends.
        self.timber([0., -0.144, 0.], [18.96, 0.050, 3.26], [69, 50, 37]);
        for (i, z) in [-1.60, -0.78, 0., 0.78, 1.60].into_iter().enumerate() {
            self.member(
                [0., -0.493, z],
                [18.65, 0.38, 0.38],
                [91, 67, 49],
                Log(14 + (i % 2) as u8),
            );
        }
        for side in [-1., 1.] {
            self.abutment(side, false);
        }

        // Split the two halves from the middle out, so the centre mark is
        // always on one piece of wood. Use cumulative stationing, no cracks
        // in the support surface and no drift at the road junction.
        self.member(
            [0., -0.109, 0.],
            [0.33, 0.109, 3.62],
            [143, 108, 76],
            CrossPlank(21),
        );
        for side in [-1., 1.] {
            let mut edge = 0.165;
            for i in 1..=30 {
                let seed = i + if side < 0. { 55 } else { 0 };
                let end = if i == 30 {
                    9.5
                } else {
                    0.165 + 9.335 * i as f32 / 30. + 0.058 * variation(seed)
                };
                let width = end - edge;
                let thickness = 0.106 + 0.007 * variation(seed + 110);
                let length = 3.6 + 0.094 * variation(seed + 357);
                let age = (16. * (1. + variation(seed + 190))) as u8;
                let colour = if matches!(seed, 60 | 61 | 23) {
                    [173, 124, 75]
                } else {
                    [123 + age, 93 + age, 62 + age]
                };
                self.member(
                    [(end + edge) * 0.5 * side, -thickness, 0.],
                    [width, thickness, length],
                    colour,
                    CrossPlank(16 + ((seed * 5 + seed / 5 + 3) % 12) as u8),
                );
                edge = end;
            }
        }
        self.rail(
            1.60,
            38,
            &[-9.02, -6.29, -3.03, -0.23, 3.18, 6.04, 9.07],
            NEAR,
        );
        self.rail(
            -1.60,
            41,
            &[-9.12, -6.14, -3.24, -0.08, 2.92, 6.21, 8.98],
            FAR,
        );
    }

    pub(super) fn footbridge(&mut self) {
        self.timber([0., -0.135, 0.], [20.38, 0.045, 1.57], [74, 53, 39]);
        for x in [-5.72, 5.72] {
            self.timber([x, -0.224, 0.], [0.72, 0.13, 1.78], TIMBER);
        }
        for (i, z) in [-0.755, 0., 0.705].into_iter().enumerate() {
            self.member(
                [0., -0.486, z],
                [20., 0.385, 0.31],
                SILL,
                Log(14 + (i % 2) as u8),
            );
        }
        for side in [-1., 1.] {
            self.abutment(side, true);
        }
        // Stagger the butt joints on the two sleepers so there is no
        // full-width seam.
        let mut edge = -0.9;
        for (i, end) in [-0.55, -0.23, 0.175, 0.51, 0.9].into_iter().enumerate() {
            let z = (end + edge) * 0.5;
            for (j, pair) in [
                -10.2,
                -5.72 + 0.14 * variation(i),
                5.72 + 0.14 * variation(i + 14),
                10.2,
            ]
            .windows(2)
            .enumerate()
            {
                let age = (9. * (1. + variation(i * 6 + j))) as u8;
                self.member(
                    [(pair[0] + pair[1]) * 0.5, -0.094, z],
                    [end - edge, 0.094, pair[1] - pair[0]],
                    [115 + age, 86 + age, 58 + age],
                    // Fit the long centre boards and shorter approaches separately.
                    SplitPlank(if j == 1 {
                        28 + i as u8
                    } else {
                        33 + ((i * 3 + j) % 5) as u8
                    }),
                );
                self.blocks.last_mut().unwrap().yaw += std::f32::consts::FRAC_PI_2;
            }
            edge = end;
        }
        self.rail(
            -0.798,
            44,
            &[-9.61, -6.12, -3.12, 0.17, 3.02, 6.46, 9.54],
            HILL,
        );
    }

    fn rail(&mut self, z: f32, sill: u8, posts: &[f32; 7], forks: [u8; 7]) {
        let (y, d, edge, breadth) = if z.abs() < 1. {
            (0.74, 0.104, 10.05, 0.179)
        } else {
            (0.75, 0.114, 9.36, 0.207)
        };
        // A straight-grained sill (jifuku) bears over the outside girder.
        // Stop each tenon 90 mm below its shoulder, clear of the boards.
        let foot = y - BlockFinish::FORK_SEAT;
        let joints = [
            -edge,
            (posts[1] + posts[2]) * 0.5,
            (posts[4] + posts[5]) * 0.5,
            edge,
        ];
        for (i, pair) in joints.windows(2).enumerate() {
            self.member(
                [(pair[0] + pair[1]) * 0.5, 0., z],
                [pair[1] - pair[0] - 0.004, foot + 0.09, breadth],
                [102 + 5 * i as u8, 77 + 4 * i as u8, 55 + 3 * i as u8],
                Log(sill + i as u8),
            );
        }
        let width = d / BlockFinish::RAIL_RATIO;
        for (i, &x) in posts.iter().enumerate() {
            let seed = if z > 0. { 43 } else { 71 } + i;
            let r = (10. * (1. + variation(seed))) as u8;
            self.member(
                [x, foot, z],
                [width, 1., width],
                [105 + r, 80 + r, 57 + r],
                ForkedPost(forks[i]),
            );
            if let Some(&next) = posts.get(i + 1) {
                // Two short poles share the open seat. Leave a visible
                // hairline between the ends, under the crossed turns.
                let a = if i == 0 { x - 0.19 } else { x + 0.003 };
                let b = if i + 2 == posts.len() {
                    next + 0.16
                } else {
                    next - 0.003
                };
                let k = (7. * (1. + variation(seed + 52))) as u8;
                self.member(
                    [(a + b) * 0.5, y - d * 0.5, z],
                    [b - a, d, d],
                    [129 + k, 96 + k, 64 + k],
                    Log(8 + ((i * 5 + usize::from(forks[1])) % 6) as u8),
                );
            }
        }
    }

    fn abutment(&mut self, side: f32, narrow: bool) {
        let (x, width, depth, base) = if narrow {
            (5.72, 2.36, 1.65, -3.1)
        } else {
            (4.93, 4.02, 2.35, -2.26)
        };
        // Cross sill and packed core. Key the larger stones into the bank
        // and overlap their lips, leaving the open channel unobstructed.
        self.timber(
            [side * x, -0.65, 0.],
            [0.54, 0.175, width - 0.09],
            [99, 75, 54],
        );
        self.solid(
            [side * x, base, 0.],
            [depth - 0.39, -base - 0.72, width - 0.44],
            [55, 51, 41],
        );
        let tiers = if narrow { 4 } else { 3 };
        let rise = (-base - 0.66) / tiers as f32;
        for row in 0..tiers {
            let y = base + rise * row as f32;
            let count = if narrow { 2 } else { 4 } + row % 2;
            let seed = (if side > 0. { 80 } else { 10 }) + row * 11;
            let mut left = -0.5 * width;
            for i in 0..count {
                let s = seed + i;
                let right = if i + 1 == count {
                    width * 0.5
                } else {
                    width * ((i + 1) as f32 / count as f32 - 0.5) + variation(s + 31) * 0.16
                };
                let centre = (left + right) * 0.5;
                let tone = (82. + 15. * row as f32 + 14. * variation(s + 29)) as u8;
                for half in [-1., 1.] {
                    let reach = 0.56 * depth + 0.14 * variation(s + 66);
                    self.member(
                        [side * (x + half * reach * 0.42), y - 0.035, centre],
                        [reach, rise + 0.066, right - left + 0.094],
                        [tone + 7, tone + 4, tone],
                        Fieldstone,
                    );
                    self.blocks.last_mut().unwrap().yaw += 0.093 * variation(s + 4);
                }
                // Chock exposed joints with smaller stream stones.
                if i + 1 < count && row + 1 < tiers {
                    self.member(
                        [side * (x - 0.46 * depth), y + rise - 0.135, right],
                        [0.35, 0.27, 0.41],
                        [tone + 22, tone + 17, tone + 9],
                        Fieldstone,
                    );
                }
                left = right;
            }
        }
    }
}

fn variation(seed: usize) -> f32 {
    let n = (seed as u32).wrapping_mul(0x9e3779b9);
    let h = (n ^ (n >> 16)).wrapping_mul(0x85ebca6b);
    (h >> 8) as f32 * (2. / 16777216.) - 1.
}
