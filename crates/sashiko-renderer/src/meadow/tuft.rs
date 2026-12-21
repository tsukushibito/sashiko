//! Shared template for the two coarse grass levels. Each strip has a base,
//! a bent midpoint and a tip. X and Y also address the projected material.
//! Coordinates are exact multiples of 1/1024. See tuft_point in meadow.hlsli.

/// Fixed local geometry used for grass LOD 3 and 4.
#[derive(Clone, Copy)]
pub enum Tuft {
    Near,
    Far,
}

impl Tuft {
    pub const fn level(level: usize) -> Option<Self> {
        match level {
            3 => Some(Self::Near),
            4 => Some(Self::Far),
            _ => None,
        }
    }

    pub const fn blades(self) -> usize {
        match self {
            Self::Near => 16,
            Self::Far => 8,
        }
    }

    /// Relative to the first vertex of each strip.
    pub const INDICES: [u32; 9] = [0, 2, 1, 1, 2, 3, 2, 4, 3];

    /// Each point is `[u, v, depth]`, with depth in multiples of the frame width.
    pub fn strips(self) -> impl Iterator<Item = [[f32; 3]; 5]> {
        (0..self.blades()).map(move |blade| self.blade(blade))
    }

    pub(super) fn blade(self, blade: usize) -> [[f32; 3]; 5] {
        let seed = (blade as u32 + 17).wrapping_mul(2654435769);
        let seed = (seed ^ (seed >> 16)).wrapping_mul(2246822519);
        let across = ((seed >> 16) & 127) as i32 - 63;
        let along = ((seed >> 23) & 127) as i32 - 63;
        let base = 128 + ((blade * 477 + 113) % 768) as i32;
        let depth = ((blade * 283 + 417) % 704) as i32 - 352;
        let tip = 800 + (seed & 223) as i32;
        let width = match self {
            Self::Near => 72,
            Self::Far => 100,
        };
        std::array::from_fn(|i| {
            let h = [0, 0, tip / 2, tip / 2, tip][i];
            let side = [-1, 1, -1, 1, 0][i];
            let bend = [0, 0, 1, 1, 3][i];
            let x = base + across * bend + side * width;
            let z = depth + along * bend + side * (((seed >> 8) & 127) as i32 - 63);
            [x.clamp(0, 1024), h, z].map(|s| s as f32 / 1024.)
        })
    }
}

#[test]
fn strips_stay_within_the_projection_and_culling_bounds() {
    for tuft in [Tuft::Near, Tuft::Far] {
        let mut span = [0_f32; 2];
        for strip in tuft.strips() {
            for [u, t, d] in strip {
                assert!((0.0..=1.).contains(&u) && (0.0..=1.).contains(&t));
                assert!(d.abs() <= 0.54);
            }
            assert_eq!(strip[0][1], 0.);
            assert_eq!(strip[1][1], 0.);
            assert!(strip[0][0] < strip[1][0] && strip[2][0] < strip[3][0]);
            assert!(strip[2][1] > 0. && strip[4][1] > strip[2][1]);
            let depth = (strip[0][2] + strip[1][2]) * 0.5;
            span = [span[0].min(depth), span[1].max(depth)];
        }
        assert!(span[0] < -0.15 && span[1] > 0.15);
    }
}
