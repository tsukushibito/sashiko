//! Hold on to fine leaf geometry where it covers the screen, without
//! switching a whole grove to player detail during a fly-through.
//! Order statistics change continuously as two crowns exchange order.
#[derive(Default)]
pub(super) struct Budget {
    projected: [f32; 5],
    triangles: f32,
}

impl Budget {
    pub(super) fn observe(&mut self, mut pixels: f32) {
        if pixels <= self.projected[4] {
            return;
        }
        for rank in &mut self.projected {
            if pixels > *rank {
                std::mem::swap(&mut pixels, rank);
            }
        }
    }

    // Use a soft boundary for trees whose middle leaves are about to
    // be grouped. A change of projected area changes the radius by
    // its square root. Leave sparse views and the far skyline alone.
    pub(super) fn count(&mut self, projected: f32, triangles: usize) {
        self.triangles += (2.5 * projected - 2.).clamp(0., 1.) * triangles as f32;
    }

    pub(super) fn reach(&self) -> f32 {
        // Make room for the detailed branches as the largest visible
        // tree approaches LOD 0. A distant view has more room for LOD 2.
        let close = (self.projected[0] / self.near_pressure()).clamp(0., 1.);
        const DISTANT: f32 = 2_000_000.;
        const CLOSE: f32 = 860_000.;
        let room = DISTANT - (DISTANT - CLOSE) * close * close;
        // Keep a floor for the nearest silhouettes, but allow a full
        // stand behind a detailed tree to use its smaller spray meshes.
        // At 40% radius the area is still 16% of an unpressured view.
        (room / self.triangles.max(room)).sqrt().max(0.40)
    }

    fn density(&self) -> f32 {
        (self.projected[4] * 2.5).clamp(0., 1.)
    }

    fn near_pressure(&self) -> f32 {
        (1.08 * self.projected[1] + self.density() * 0.80).max(1.)
    }

    pub(super) fn balance(
        &self,
        [near, middle, far, last]: [f32; 4],
        leaves: usize,
        reach: f32,
    ) -> [f32; 4] {
        let density = self.density();
        let first = near / self.near_pressure();
        // A small understory plant has far fewer triangles in its
        // thinned shoots than a mature tree. Allow a denser row of
        // shrubs to hold that level. The work grows with projected
        // area, so adjust the linear threshold by the square root.
        let cost = (leaves as f32 / 90_000.).clamp(0.25, 1.).sqrt();
        let second = middle
            / (cost * 1.14 * self.projected[3] * middle / near.max(1e-7) + density * 0.25).max(1.);
        let third = far * (1. - 0.14 * density) * reach;
        let second = second.min(third * 0.9);
        [first.min(second * 0.88), second, third, last]
    }
}

/// Keep the next candidate to make the cutoff follow camera motion
/// without sorting the forest a second time.
#[derive(Default)]
pub(super) struct Tips {
    projected: [(usize, f32); 3],
}

impl Tips {
    pub(super) fn offer(&mut self, rank: usize, ratio: f32) {
        let mut entry = (rank, ratio);
        for slot in &mut self.projected {
            if entry.1 > slot.1 {
                std::mem::swap(slot, &mut entry);
            }
        }
    }

    pub(super) fn keep(&self, rank: usize, pixel: f32, errors: &mut [f32; 4]) {
        let threshold = (self.projected[2].1 * 1.12).max(1.);
        for &(i, ratio) in &self.projected[..2] {
            if rank == i && ratio > 0. {
                errors[1] = errors[1].max(pixel * ratio / threshold).min(errors[3]);
                errors[2] = errors[2].max(errors[1]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn area_estimate_leaves_room_for_the_nearest_crown() {
        let mut b = Budget::default();
        b.count(0.8, usize::MAX);
        assert_eq!(b.reach(), 1.);
        // Half of the first group and all of the second group:
        // below the distant allowance, twice the close allowance.
        b.count(1., 1_720_000);
        b.count(1.2, 860_000);
        assert_eq!(b.triangles, 1_720_000.);
        assert_eq!(b.reach(), 1.);
        b.observe(0.75);
        assert!((b.reach() - (1_358_750_f32 / 1_720_000.).sqrt()).abs() < 1e-5);
        b.observe(1.);
        assert!((b.reach() - 0.5_f32.sqrt()).abs() < 1e-5);
        b.count(2., 1_500_000);
        assert!((b.reach() - (860_000_f32 / 3_220_000.).sqrt()).abs() < 0.00001);
        b.count(2., 3_000_000);
        assert_eq!(b.reach(), 0.4);
    }

    #[test]
    fn only_the_two_largest_visible_tips_can_extend_the_second_level() {
        let mut tips = Tips::default();
        for (rank, size) in [0., 0.9, 1.3, 2., 1.1, 4.].into_iter().enumerate() {
            tips.offer(rank, size);
        }
        let base = [0.01, 0.02, 0.04, 0.08];
        for rank in 0..9 {
            let mut errors = base;
            tips.keep(rank, 0.05, &mut errors);
            assert_eq!(errors[0], base[0]);
            assert_eq!(errors[3], base[3]);
            assert_eq!(errors[1] > base[1], matches!(rank, 3 | 5));
            assert!(errors.windows(2).all(|p| p[0] <= p[1]));
        }
    }

    #[test]
    fn contracting_the_middle_band_keeps_all_errors_ordered() {
        let budget = Budget::default();
        let errors = budget.balance([0.019, 0.021, 0.022, 0.06], 24_000, 0.65);
        assert!(errors.windows(2).all(|p| p[0] < p[1]));
        assert_eq!(errors[3], 0.06);
    }

    #[test]
    fn pressure_preserves_the_outer_threshold() {
        let mut b = Budget::default();
        let errors = [0.01, 0.02, 0.04, 0.08];
        b.observe(3.);
        assert_eq!(b.balance(errors, 100_000, b.reach()), errors);
        b.observe(1.41);
        assert!(b.balance(errors, 100_000, b.reach())[0] < errors[0]);
        assert_eq!(b.balance(errors, 100_000, b.reach())[1], errors[1]);
        for _ in 0..18 {
            b.observe(0.8);
        }
        assert!(b.balance(errors, 100_000, b.reach())[1] < errors[1]);
        assert!(b.balance(errors, 25_000, b.reach())[1] > b.balance(errors, 100_000, b.reach())[1]);
        assert_eq!(
            b.balance(errors, 25_000, b.reach())[2..],
            b.balance(errors, 100_000, b.reach())[2..]
        );
        assert!(b.balance(errors, 100_000, b.reach())[2] < errors[2]);
        assert_eq!(b.balance(errors, 100_000, b.reach())[3], errors[3]);
    }
}
