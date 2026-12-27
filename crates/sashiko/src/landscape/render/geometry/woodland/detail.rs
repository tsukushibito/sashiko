//! Hold on to fine leaf geometry where it covers the screen, without
//! switching a whole grove to player detail during a fly-through.
//! Order statistics change continuously as two crowns exchange order.
#[derive(Default)]
pub(super) struct Budget([f32; 5]);

impl Budget {
    pub(super) fn observe(&mut self, mut pixels: f32) {
        if pixels <= self.0[4] {
            return;
        }
        for rank in &mut self.0 {
            if pixels > *rank {
                std::mem::swap(&mut pixels, rank);
            }
        }
    }
    pub(super) fn balance(&self, [near, middle, far, last]: [f32; 4], leaves: usize) -> [f32; 4] {
        let density = (self.0[4] * 2.5).clamp(0., 1.);
        let first = near / (1.08 * self.0[1] + density * 0.80).max(1.);
        // A small understory plant has far fewer triangles in its
        // thinned shoots than a mature tree. Allow a denser row of
        // shrubs to hold that level. The work grows with projected
        // area, so adjust the linear threshold by the square root.
        let cost = (leaves as f32 / 90_000.).clamp(0.25, 1.).sqrt();
        let second =
            middle / (cost * 1.14 * self.0[3] * middle / near.max(1e-7) + density * 0.25).max(1.);
        [
            first.min(second * 0.88),
            second,
            far * (1. - 0.14 * density),
            last,
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pressure_preserves_the_outer_threshold() {
        let mut b = Budget::default();
        let errors = [0.01, 0.02, 0.04, 0.08];
        b.observe(3.);
        assert_eq!(b.balance(errors, 100_000), errors);
        b.observe(1.41);
        assert!(b.balance(errors, 100_000)[0] < errors[0]);
        assert_eq!(b.balance(errors, 100_000)[1], errors[1]);
        for _ in 0..18 {
            b.observe(0.8);
        }
        assert!(b.balance(errors, 100_000)[1] < errors[1]);
        assert!(b.balance(errors, 25_000)[1] > b.balance(errors, 100_000)[1]);
        assert_eq!(
            b.balance(errors, 25_000)[2..],
            b.balance(errors, 100_000)[2..]
        );
        assert!(b.balance(errors, 100_000)[2] < errors[2]);
        assert_eq!(b.balance(errors, 100_000)[3], errors[3]);
    }
}
