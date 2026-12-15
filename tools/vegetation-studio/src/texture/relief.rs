//! Bake derivatives in texture space. Tiles repeat across the seam, while
//! the four independent sprays must never pick up a neighbour's relief.
#[derive(Clone, Copy)]
pub(super) enum Grid {
    Tile(usize),
    Atlas(usize),
}

pub(super) fn light([r, g, b, _]: [u8; 4]) -> f32 {
    (f32::from(r) + 2. * f32::from(g) + f32::from(b)) / 1020.
}

impl Grid {
    fn side(self) -> usize {
        match self {
            Self::Tile(n) | Self::Atlas(n) => n,
        }
    }

    fn neighbours(self, i: usize, step: usize) -> [usize; 2] {
        match self {
            Self::Tile(n) => [(i + n - step) % n, (i + step) % n],
            Self::Atlas(n) => {
                let half = n / 2;
                let start = i / half * half;
                [
                    i.saturating_sub(step).max(start),
                    (i + step).min(start + half - 1),
                ]
            }
        }
    }

    /// Separable binomial filter with a power-of-two spacing between taps.
    pub fn smooth(self, input: &[f32], step: usize) -> Vec<f32> {
        let side = self.side();
        let pass = |src: &[f32], stride: usize| {
            (0..src.len())
                .map(|i| {
                    let coord = (i / stride) % side;
                    let [lo, hi] = self.neighbours(coord, step);
                    let base = i - coord * stride;
                    (src[base + stride * lo] + 2. * src[i] + src[base + stride * hi]) * 0.25
                })
                .collect::<Vec<_>>()
        };
        pass(&pass(input, 1), side)
    }

    pub fn slope(self, field: &[f32], x: usize, y: usize, step: usize) -> [f32; 2] {
        let n = self.side();
        let [l, r] = self.neighbours(x, step);
        let [t, b] = self.neighbours(y, step);
        [
            field[y * n + l] - field[y * n + r],
            field[t * n + x] - field[b * n + x],
        ]
    }
}
