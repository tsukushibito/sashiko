//! CPU reference used for A/B captures.
use super::{WorldPage, history::History, layout::*};
pub(super) struct Reference {
    slots: Box<[Packed]>,
    list: Box<[[u8; 4]]>,
}
impl Reference {
    pub(super) fn new() -> Self {
        Self {
            slots: vec![[0; RECORD]; CAPACITY].into_boxed_slice(),
            list: vec![[0; 4]; LIST as usize / 4].into_boxed_slice(),
        }
    }
    pub(super) fn stage(&mut self, page: &WorldPage) {
        self.slots.copy_from_slice(page.slots());
    }
    // Reference path for A/B captures. Uses the same geometry, density and sorting
    // buckets. CPU readback of depth would serialize the pipeline, so it omits Hi-Z.
    pub(super) fn classify(
        &mut self,
        cam: &Camera,
        history: &mut History,
        prior: [u64; BLOCKS],
        current: [u64; BLOCKS],
    ) -> &[u8] {
        let mut counts = [0usize; BINS];
        let (old, next, valid) = history.banks();
        self.list.fill([0; 4]);
        let distance = |[x, y, z]: [f32; 3]| {
            ((x - cam[4][0]).powi(2) + (y - cam[4][1]).powi(2) + (z - cam[4][2]).powi(2)).sqrt()
        };
        for (i, packed) in self.slots.iter().enumerate() {
            let mut state = if valid && prior[i / BLOCK_SIZE] == current[i / BLOCK_SIZE] {
                old[i]
            } else {
                0
            };
            next[i] = state;
            let p: [f32; 16] = std::array::from_fn(|n| {
                f32::from_le_bytes(packed[n * 4..n * 4 + 4].try_into().unwrap())
            });
            if p[3] == 0. {
                continue;
            }
            let center = [p[0], p[1] + p[3] * 0.5, p[2]];
            let mut weight = ((p[6] - distance(center)) * 8. / p[6]).clamp(0., 1.);
            if p[15] != 0. {
                let blend =
                    ((1.1 - distance([p[12], p[13], p[14]]) / p[15].abs()) * 5.).clamp(0., 1.);
                weight *= if p[15] > 0. { blend } else { 1. - blend };
            }
            if p[7] == 0. {
                let rank = ((p[0].to_bits().wrapping_mul(2654435761)
                    ^ p[2].to_bits().wrapping_mul(2246822519))
                    >> 24) as f32
                    / 256.;
                weight *= ((cam[7][0] - rank) * 16.).clamp(0., 1.);
            }
            let coverage = (weight * 255.).round() as u32;
            if coverage == 0 {
                continue;
            }
            let clip: [f32; 4] = std::array::from_fn(|j| {
                center[0] * cam[0][j] + center[1] * cam[1][j] + center[2] * cam[2][j] + cam[3][j]
            });
            let span: [f32; 4] = std::array::from_fn(|j| {
                (p[4] + p[5].abs()) * (cam[0][j].abs() + cam[2][j].abs())
                    + p[3] * 0.5 * cam[1][j].abs()
                    + 0.0001
            });
            let w = clip[3] + span[3];
            if w <= 0.
                || clip[2] + span[2] < 0.
                || clip[2] - span[2] > w
                || (0..2).any(|j| clip[j].abs() - span[j] > w)
            {
                continue;
            }
            let ratio = p[4] * cam[5][2] / clip[3].max(0.01) / cam[5][3];
            if ratio > 1.12 {
                state = 1
            } else if ratio < 0.88 {
                state = -1
            }
            next[i] = state;
            let detail = (((ratio - 1.) * 2. + 0.5 + 0.08 * state as f32).clamp(0., 1.) * 255.)
                .round() as u32;
            let bin = if p[7] == 0. { 0 } else { 2 };
            for (j, active) in [(bin, detail > 0), (bin + 1, detail < 255)] {
                if active {
                    self.list[64 + j * CAPACITY + counts[j]] =
                        (i as u32 | (coverage << 12) | (detail << 20)).to_le_bytes();
                    counts[j] += 1;
                }
            }
        }
        for (dst, n) in self.list.iter_mut().zip(counts) {
            *dst = (n as u32).to_le_bytes();
        }
        self.list.as_flattened()
    }
}
