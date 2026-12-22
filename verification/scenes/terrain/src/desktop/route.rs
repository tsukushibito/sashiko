//! Reproducible ground-relative camera paths. Compute from the simulation
//! tick, independent of GPU speed, accumulated integration error or weather.
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, clap::ValueEnum)]
pub(super) enum WideRoute {
    /// Original 240-tick diagonal round trip.
    Sweep,
    /// 1.5 m/s along the Z axis.
    Walk,
    /// 6 m/s along the Z axis.
    Run,
    /// 24 m/s along the Z axis.
    Drive,
    /// Glance to one side, turn back, then brake and look back.
    Turn,
    /// Jump between opposite corners of the route, holding each new view for four seconds.
    Jump,
    /// Follow a circle at 36 m/s across changing tile boundaries.
    Loop,
}

impl WideRoute {
    pub fn cut(self, tick: u32) -> bool {
        self == Self::Jump && tick % 240 == 121
    }

    // Offset from terrain centre (X, Z), yaw and pitch. The initial
    // position and every subsequent draw use exactly the same path.
    pub fn pose(self, tick: u32, size: f32) -> ([f32; 2], f32, f32) {
        let t = tick - 1;
        let radius = size * 0.375;
        // Run alongside the trees and boulders scattered near the origin.
        // Crossing Z=0 still exercises a tile edge on all wide fixtures.
        let lane = 72.;
        let (xz, yaw) = match self {
            Self::Sweep => {
                let f = 0.5 - 0.5 * (t as f32 * TAU / 240.).cos();
                let d = radius.min(224.) * (2. * f - 1.);
                return ([d, -d], 0.27 - 0.6 * f, -0.32 - 0.2 * f);
            }
            Self::Walk | Self::Run | Self::Drive => {
                let speed = match self {
                    Self::Walk => 1.5,
                    Self::Run => 6.,
                    _ => 24.,
                };
                // Ten seconds forward, ten in reverse. A 256 m square
                // fits even the fastest pass. Cross the centre at 5 s.
                let seconds = (t % 1200).abs_diff(600) as f32 / 60. - 5.;
                ([lane, seconds * speed], 0.)
            }
            Self::Turn => {
                let step = t % 600;
                let distance = 180 - step.abs_diff(180).min(180);
                let pan = |start| (step.saturating_sub(start) as f32 / 12.).min(1.);
                let glance = FRAC_PI_2 * (pan(90) - pan(126));
                let reverse = PI * (pan(174) - pan(480));
                ([lane, 9. - distance as f32 * 0.1], glance + reverse)
            }
            Self::Jump => {
                if (t + 120) % 480 < 240 {
                    ([-radius, radius], FRAC_PI_4)
                } else {
                    ([radius, -radius], -3. * FRAC_PI_4)
                }
            }
            Self::Loop => {
                // Keep yaw continuous through the wrap at 2π.
                let angle = (f64::from(t) * 0.6 / f64::from(radius)) as f32;
                let (s, c) = angle.sin_cos();
                ([radius * c, -radius * s], -angle)
            }
        };
        (xz, yaw, -0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_passes_share_the_midpoint_and_follow_metres_per_second() {
        for (route, speed) in [
            (WideRoute::Walk, 1.5),
            (WideRoute::Run, 6.),
            (WideRoute::Drive, 24.),
        ] {
            let z = |t| route.pose(t, 384.).0[1];
            assert_eq!(z(301), 0.);
            assert_eq!(z(301) - z(361), speed);
            assert_eq!(z(1), z(1201));
            assert_eq!(z(1), -z(601));
        }
    }

    #[test]
    fn turns_reverse_then_hold_without_a_cut() {
        let route = WideRoute::Turn;
        let view = |tick| route.pose(tick, 384.);
        assert_eq!(view(103).1, FRAC_PI_2);
        assert_eq!(view(180).0, view(182).0);
        assert_eq!(view(187).1, PI);
        assert_ne!(view(360), view(361));
        assert_eq!(view(361), view(481));
        assert_ne!(view(481).1, view(482).1);
        assert_eq!(view(493), view(1));
        assert!(!(1..=600).any(|tick| route.cut(tick)));
    }

    #[test]
    fn jumps_cut_history_exactly_on_landing() {
        let route = WideRoute::Jump;
        for t in 2..=720 {
            let moved = route.pose(t, 1024.) != route.pose(t - 1, 1024.);
            assert_eq!(moved, route.cut(t));
            assert_eq!(moved, matches!(t, 121 | 361 | 601));
        }
    }

    #[test]
    fn continuous_loop_does_not_jump_at_the_wrap() {
        for size in [384., 1024., 4096.] {
            let (mut prev, mut yaw, _) = WideRoute::Loop.pose(1, size);
            for tick in 2..=36000 {
                let (pos, angle, _) = WideRoute::Loop.pose(tick, size);
                let step = (pos[0] - prev[0]).hypot(pos[1] - prev[1]);
                assert!((step - 0.6).abs() < 0.004);
                assert!((angle - yaw).abs() < 0.005);
                prev = pos;
                yaw = angle;
            }
        }
    }
}
