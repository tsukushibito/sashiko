//! Volumes for judging scale, silhouettes and passage before detailed art.
use super::*;
use sashiko::terrain::{BlockFinish, TerrainBlock};

type Tint = [u8; 3];
const TIMBER: Tint = [102, 74, 51];
const SILL: Tint = [77, 57, 45];
const STONE: Tint = [142, 135, 120];

struct Site<'a> {
    blocks: &'a mut Vec<TerrainBlock>,
    base: [f32; 3],
    yaw: f32,
}

impl Site<'_> {
    fn solid(&mut self, [x, y, z]: [f32; 3], size: [f32; 3], tint: Tint) {
        self.taper([x, y, z], size, [size[0], size[2]], tint);
    }
    fn taper(&mut self, [x, y, z]: [f32; 3], size: [f32; 3], top: [f32; 2], tint: Tint) {
        let [a, h, b] = self.base;
        let (s, c) = self.yaw.sin_cos();
        self.blocks.push(TerrainBlock {
            base: [a + c * x - s * z, h + y, b + s * x + c * z],
            size,
            top,
            yaw: self.yaw,
            tint,
            finish: BlockFinish::Plain,
        });
    }
    fn timber(&mut self, p: [f32; 3], size: [f32; 3], tint: Tint) {
        self.solid(p, size, tint);
        self.blocks.last_mut().unwrap().finish = BlockFinish::Timber;
    }
    fn bridge(&mut self) {
        // A continuous sub-deck closes the thin joints to rain. The centre
        // of a tread sits directly over the crossing datum.
        self.timber([0., -0.235, 0.], [19., 0.164, 3.46], SILL);
        let pitch = 19. / 61.;
        for i in 0..61 {
            let shade = (((i * 41 + 7) % 17) as u8) * 2;
            self.timber(
                [(i as f32 - 30.) * pitch, -0.071, 0.],
                [pitch - 0.006, 0.071, 3.60],
                [121 + shade, 104 + shade, 87 + shade],
            );
        }
        for side in [-1., 1.] {
            // Alternating half blocks lap the joints at the ends of the
            // abutments. The rubble core closes the gaps to light and rain.
            self.solid([4.9 * side, -2.28, 0.], [1.89, 1.55, 3.72], [52, 48, 41]);
            for row in 0..4 {
                let ends: &[f32] = if row % 2 == 0 {
                    &[-1.95, -0.66, 0.64, 1.95]
                } else {
                    &[-1.95, -1.26, 0.04, 1.31, 1.95]
                };
                let joint = 4.67 + 0.48 * (row % 2) as f32;
                let tint = [71, 78, 96, 119][row];
                for (k, span) in ends.windows(2).enumerate() {
                    let spread = 0.01 * ((k * 9 + row * 7) % 6) as f32;
                    for [a, b] in [[3.72 - spread, joint], [joint, 6.04 + spread]] {
                        let fade = ((row * 11 + k * 7 + (a * 17.) as usize) % 19) as u8;
                        let v = tint + fade;
                        self.solid(
                            [
                                (a + b) * 0.5 * side,
                                -2.28 + row as f32 * 0.40,
                                (span[0] + span[1]) * 0.5,
                            ],
                            [b - a - 0.009, 0.393, span[1] - span[0] - 0.009],
                            [v, v + 2, v - 8],
                        );
                        self.blocks.last_mut().unwrap().finish = BlockFinish::Masonry;
                    }
                }
            }
            self.timber([4.9 * side, -0.687, 0.], [2.21, 0.177, 3.88], [92, 76, 61]);
            self.timber([0., -0.51, 1.22 * side], [17.6, 0.32, 0.34], SILL);
            self.timber([0., -0.32, 1.71 * side], [19., 0.26, 0.18], [111, 98, 81]);
            // Align the rail joints to the posts. Short spans preserve
            // the grain density and let the sun bleach each beam differently.
            for span in 0..8 {
                let shade = ((span * 7) % 13) as u8;
                let x = (span as f32 - 3.5) * 2.29;
                self.timber(
                    [x, 0.60, 1.64 * side],
                    [2.289, 0.123, 0.138],
                    [123 + shade, 109 + shade, 87 + shade],
                );
                self.timber(
                    [x, 0.217, 1.64 * side],
                    [2.289, 0.092, 0.116],
                    [105 + shade, 89 + shade, 69 + shade],
                );
            }
            for i in -4..=4 {
                let x = i as f32 * 2.29;
                self.timber(
                    [x, -0.16, 1.64 * side],
                    [0.191, 0.968, 0.199],
                    [111, 98, 78],
                );
                self.solid([x, 0.808, 1.64 * side], [0.202, 0.028, 0.212], [80, 74, 66]);
            }
            for i in -9..=9 {
                self.solid(
                    [i as f32 * 1.0, -0.219, 1.82 * side],
                    [0.042, 0.042, 0.042],
                    [67, 67, 62],
                );
            }
        }
        for x in [-5.3, 5.3] {
            self.timber([x, -0.65, 0.], [0.38, 0.22, 3.34], TIMBER);
            for z in [-1.12, 1.12] {
                self.timber([x, -2.51, z], [0.34, 1.96, 0.34], SILL);
            }
        }
    }
    // Split planks running lengthwise distinguish the narrow footbridge
    // from the broad transverse boards on the cart bridge downstream.
    fn footbridge(&mut self) {
        self.timber([0., -0.16, 0.], [1.7, 0.082, 20.4], SILL);
        for i in -2_i32..=2 {
            for j in -1_i32..=1 {
                let v = (i * 7 + j * 13).rem_euclid(19) as u8;
                self.timber(
                    [i as f32 * 0.36, -0.078, j as f32 * 6.8],
                    [0.354, 0.078, 6.792],
                    [118 + v, 99 + v, 78 + v],
                );
            }
        }
        for side in [-1., 1.] {
            self.timber([side * 0.66, -0.51, 0.], [0.27, 0.35, 19.6], SILL);
            self.taper(
                [0., -3.1, side * 5.75],
                [2.6, 2.37, 1.54],
                [2.24, 1.24],
                STONE,
            );
            self.blocks.last_mut().unwrap().finish = BlockFinish::Masonry;
            self.timber([0., -0.73, side * 5.75], [2.19, 0.22, 0.44], TIMBER);
            for i in -3..=3 {
                self.timber(
                    [side * 0.84, -0.22, i as f32 * 2.91],
                    [0.124, 1.22, 0.14],
                    TIMBER,
                );
            }
            for j in [-1., 1.] {
                self.timber(
                    [side * 0.84, 0.82, j * 4.48],
                    [0.14, 0.104, 8.96],
                    [141, 119, 93],
                );
            }
        }
    }
    fn farmhouse(&mut self, i: usize) {
        let w = [12.6, 10.5, 13.4, 11.6, 12., 10.2, 12.1, 11.8][i];
        let d = [7.4, 6.6, 8.0][i % 3];
        let h = if matches!(i, 2 | 4) { 4.32 } else { 3.32 };
        let roof = [[79, 82, 85], [104, 98, 90], [72, 76, 81], [91, 93, 97]][i % 4];
        let plaster = [[223, 208, 176], [231, 221, 208], [214, 192, 152]][i % 3];
        self.taper(
            [0., -1., 0.],
            [w + 0.86, 1.48, d + 0.95],
            [w + 0.41, d + 0.5],
            STONE,
        );
        self.solid([0., 0.45, 0.], [w, h - 0.45, d], plaster);
        self.solid([0., 0.44, 0.], [w + 0.18, 0.89, d + 0.11], TIMBER);
        self.solid([0., h - 0.29, 0.], [w + 1.34, 0.3, d + 1.28], SILL);
        let rise = 0.31 * d;
        self.taper([0., h, 0.], [w + 2., rise, d + 1.9], [w - 3.9, 0.28], roof);
        self.solid([0., h + rise - 0.085, 0.], [w - 3.22, 0.3, 0.36], SILL);
        for side in [-1., 1.] {
            let z = side * d * 0.5;
            for b in -2..=2 {
                let x = b as f32 * (w - 0.16) * 0.25;
                self.solid([x, 0.46, z], [0.18, h - 0.51, 0.21], SILL);
                if b < 2 {
                    let entry = b == 0 && side > 0.;
                    let y = if entry { 0.49 } else { 1.31 };
                    self.solid(
                        [x + w * 0.125, y, z],
                        [w * 0.25 - 0.36, 2.54 - y, 0.16],
                        if entry { TIMBER } else { [67, 59, 47] },
                    );
                }
            }
            self.solid([side * w * 0.5, 1.35, 0.], [0.11, 1.11, 2.86], SILL);
        }
        self.solid([1., 0., d * 0.5 + 0.46], [w * 0.61, 0.48, 1.34], TIMBER);
        if i % 3 != 1 {
            let x = if i.is_multiple_of(2) {
                -w * 0.5
            } else {
                w * 0.5
            };
            self.solid([x, -0.6, d * 0.32], [4.35, 3.35, 4.1], TIMBER);
            self.taper([x, 2.75, d * 0.32], [5.4, 1.04, 5.2], [2.4, 0.19], roof);
        }
    }
}

pub(super) fn build(
    scene: &mut TerrainLayout,
    bed: &sashiko::terrain::TerrainDetail,
) -> Result<()> {
    Site {
        blocks: &mut scene.blocks,
        base: [66., super::DECK, 0.],
        yaw: 0.,
    }
    .bridge();
    Site {
        blocks: &mut scene.blocks,
        base: climb::CROSSING,
        yaw: 0.,
    }
    .footbridge();
    // A vermilion band at the fork, the far landing and the first hairpin.
    // Keep these off the tread, with the foot sunk into the actual verge.
    for [x, z, yaw] in [
        [172.5, -28.1, 0.32],
        [181., -73.4, -0.25],
        [144.4, -175., 0.14],
    ] {
        let mut post = Site {
            blocks: &mut scene.blocks,
            base: [
                x,
                bed.height([x, z]).ok_or("trail marker outside valley")?,
                z,
            ],
            yaw,
        };
        post.timber([0., -0.26, 0.], [0.19, 1.65, 0.19], [136, 102, 71]);
        post.solid([0., 1.04, 0.], [0.203, 0.25, 0.203], [211, 55, 32]);
    }
    for (i, &[x, z, y, yaw]) in FARMS.iter().enumerate() {
        Site {
            blocks: &mut scene.blocks,
            base: [x, y, z],
            yaw,
        }
        .farmhouse(i);
    }
    Ok(())
}
