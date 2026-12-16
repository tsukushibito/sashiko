//! Bake derivatives in texture space. Tiles repeat across the seam, while
//! independent sprays and herb cutouts must not blur into their neighbours.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Atlas {
    Sprays,
    Understory,
    Flowers,
}

#[derive(Clone, Copy)]
pub(super) enum Grid {
    Tile(usize),
    Atlas(usize, Atlas),
}

pub(super) fn light([r, g, b, _]: [u8; 4]) -> f32 {
    (f32::from(r) + 2. * f32::from(g) + f32::from(b)) / 1020.
}

impl Grid {
    fn side(self) -> usize {
        match self {
            Self::Tile(n) | Self::Atlas(n, _) => n,
        }
    }

    fn neighbours(self, i: usize, other: usize, step: usize, vertical: bool) -> [usize; 2] {
        match self {
            Self::Tile(n) => [(i + n - step) % n, (i + step) % n],
            Self::Atlas(n, layout) => {
                let size = n / if layout == Atlas::Sprays { 2 } else { 4 };
                let cell = i / size;
                // The two fern fronds span rows 1 and 2.
                let (start, end) = if layout == Atlas::Understory
                    && vertical
                    && other < 2 * size
                    && (1..=2).contains(&cell)
                {
                    (size, 3 * size)
                } else {
                    (cell * size, (cell + 1) * size)
                };
                [i.saturating_sub(step).max(start), (i + step).min(end - 1)]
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
                    let other = if stride == 1 { i / side } else { i % side };
                    let [lo, hi] = self.neighbours(coord, other, step, stride != 1);
                    let base = i - coord * stride;
                    (src[base + stride * lo] + 2. * src[i] + src[base + stride * hi]) * 0.25
                })
                .collect::<Vec<_>>()
        };
        pass(&pass(input, 1), side)
    }

    pub fn slope(self, field: &[f32], x: usize, y: usize, step: usize) -> [f32; 2] {
        let n = self.side();
        let [l, r] = self.neighbours(x, y, step, false);
        let [t, b] = self.neighbours(y, x, step, true);
        [
            field[y * n + l] - field[y * n + r],
            field[t * n + x] - field[b * n + x],
        ]
    }
}
