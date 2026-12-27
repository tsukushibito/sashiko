//! Volumes for judging scale, silhouettes and passage before detailed art.
use super::*;
use sashiko::terrain::TerrainBlock;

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
        });
    }
    fn bridge(&mut self) {
        // The tread is uninterrupted at each beam. Even the underside is
        // present for a low waterline view. Keep the main channel unobstructed.
        self.solid([0., -0.22, 0.], [19., 0.22, 3.46], [164, 129, 96]);
        for side in [-1., 1.] {
            self.solid([8.42 * side, -2.34, 0.], [2.1, 2.11, 3.73], STONE);
            self.solid([0., -0.51, 1.22 * side], [17.6, 0.32, 0.34], SILL);
            self.solid([0., -0.19, 1.71 * side], [19., 0.29, 0.18], TIMBER);
            self.solid([0., 0.56, 1.64 * side], [18.86, 0.093, 0.14], TIMBER);
            for i in -4..=4 {
                self.solid(
                    [i as f32 * 2.29, -0.12, 1.64 * side],
                    [0.14, 0.88, 0.14],
                    SILL,
                );
            }
        }
        for x in [-5.3, 5.3] {
            self.solid([x, -0.65, 0.], [0.38, 0.22, 3.34], TIMBER);
            for z in [-1.12, 1.12] {
                self.solid([x, -2.51, z], [0.34, 1.96, 0.34], SILL);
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

pub(super) fn build(scene: &mut TerrainLayout) {
    Site {
        blocks: &mut scene.blocks,
        base: [66., super::DECK, 0.],
        yaw: 0.,
    }
    .bridge();
    for (i, &[x, z, y, yaw]) in FARMS.iter().enumerate() {
        Site {
            blocks: &mut scene.blocks,
            base: [x, y, z],
            yaw,
        }
        .farmhouse(i);
    }
}
