//! Fixed targets in the local frame at action start. Corrections affect motion
//! only. The owner still advances events and resolves every step against physics.
use super::{AnimationError, ClipTimeline, DVec3, Invalid, NonZeroU32, RootMotion};
use std::{f64::consts::TAU, ops::Range};

#[derive(Clone, Copy, Debug)]
pub struct WarpLimits {
    /// Largest change to the authored endpoint, in metres.
    pub distance: f64,
    /// Largest change to the final heading, in radians.
    pub yaw: f64,
}

/// A single action and a fixed goal. Construct with
/// `start.to(world_goal)` when both are world-space transforms.
/// A window of 5..20 keeps boundary 5 intact and reaches the goal at 20.
/// The original local increments resume on tick 21.
pub struct MotionWarp<'a> {
    clip: &'a ClipTimeline,
    rate: NonZeroU32,
    window: Range<u64>,
    residual: RootMotion,
    cancelled: bool,
}

impl<'a> MotionWarp<'a> {
    pub fn new(
        clip: &'a ClipTimeline,
        rate: NonZeroU32,
        window: Range<u64>,
        goal: RootMotion,
        limits: WarpLimits,
    ) -> Result<Self, AnimationError> {
        if window.is_empty() || clip.finished_at(window.end - 1, rate) {
            return Err(Invalid("warp window outside the action"));
        }
        let end = clip.displacement(0, window.end, rate);
        let offset = DVec3::from(goal.translation) - DVec3::from(end.translation);
        let angle = goal.yaw - end.yaw;
        // Keep authored revolutions, taking the shortest correction only.
        let yaw = angle - (angle / TAU).round() * TAU;
        if !limits.distance.is_finite()
            || !limits.yaw.is_finite()
            || !offset.is_finite()
            || !yaw.is_finite()
            || offset.length() > limits.distance
            || yaw.abs() > limits.yaw
        {
            return Err(Invalid("warp correction outside limits"));
        }
        Ok(Self {
            clip,
            rate,
            window,
            residual: RootMotion {
                translation: offset.into(),
                yaw,
            },
            cancelled: false,
        })
    }

    fn adjusted(&self, tick: u64) -> RootMotion {
        let nominal = self.clip.displacement(0, tick, self.rate);
        let t = (tick - self.window.start) as f64 / (self.window.end - self.window.start) as f64;
        // Zero derivative at both boundaries. Translation stays in the
        // action-start frame even while heading changes inside the window.
        let w = t * t * (3. - 2. * t);
        RootMotion {
            translation: (DVec3::from(nominal.translation)
                + DVec3::from(self.residual.translation) * w)
                .into(),
            yaw: nominal.yaw + self.residual.yaw * w,
        }
    }

    /// Feed this local delta to the motor once, never the absolute goal.
    pub fn motion_at_tick(&self, tick: u64) -> RootMotion {
        if self.cancelled || tick <= self.window.start || tick > self.window.end {
            return self.clip.motion_at_tick(tick, self.rate);
        }
        self.adjusted(tick - 1).to(self.adjusted(tick))
    }

    /// Discard pending corrections after a block or an interruption. Subsequent
    /// deltas are the authored local steps, relative to the actual resolved pose.
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    const HZ: NonZeroU32 = NonZeroU32::MIN;
    const LIMIT: WarpLimits = WarpLimits {
        distance: 0.6,
        yaw: 0.5,
    };

    fn clip() -> ClipTimeline {
        ClipTimeline::new(
            4,
            HZ,
            false,
            vec![],
            (0..=4).map(|i| [0., 0., f64::from(i)]).collect(),
        )
        .unwrap()
        .with_root_yaw(vec![0., 1., PI, TAU - 0.1, TAU])
        .unwrap()
    }

    #[test]
    fn reaches_in_world_space_preserving_turns_and_outside_steps() {
        let c = clip();
        let rate = NonZeroU32::new(4).unwrap();
        let start = RootMotion {
            translation: [10., 3., -1.],
            yaw: PI / 2.,
        };
        let goal = RootMotion {
            translation: [13.2, 3.1, -1.3],
            yaw: PI / 2. + 0.1,
        };
        let warp = MotionWarp::new(&c, rate, 4..12, start.to(goal), LIMIT).unwrap();
        let mut pose = start;
        for i in 1..=12 {
            let step = warp.motion_at_tick(i);
            if i <= 4 {
                assert_eq!(step, c.motion_at_tick(i, rate));
            }
            pose = pose.then(step);
        }
        assert!(DVec3::from(pose.to(goal).translation).length() < 1e-10);
        assert!((pose.yaw - goal.yaw - TAU).abs() < 1e-10);
        for i in 13..=17 {
            assert_eq!(warp.motion_at_tick(i), c.motion_at_tick(i, rate));
        }
    }

    #[test]
    fn bounded_window_and_cancellation_do_not_catch_up() {
        let c = clip();
        let target = RootMotion {
            translation: [0.1, 0., 3.],
            yaw: 0.3,
        };
        for window in [1..1, 0..5] {
            assert!(MotionWarp::new(&c, HZ, window, target, LIMIT).is_err());
        }
        for goal in [
            RootMotion { yaw: 0.6, ..target },
            RootMotion {
                yaw: f64::NAN,
                ..target
            },
            RootMotion {
                translation: [0., 0., 4.],
                ..target
            },
        ] {
            assert!(MotionWarp::new(&c, HZ, 0..3, goal, LIMIT).is_err());
        }
        let mut warp = MotionWarp::new(&c, HZ, 0..3, target, LIMIT).unwrap();
        assert_ne!(warp.motion_at_tick(1), c.motion_at_tick(1, HZ));
        warp.cancel();
        assert!(warp.is_cancelled());
        for t in 2..=4 {
            assert_eq!(warp.motion_at_tick(t), c.motion_at_tick(t, HZ));
        }
    }
}
