//! Y-up rigid motion. Positive yaw rotates +Z toward +X. Keep the angle
//! unwrapped so multiple turns and sub-frame samples have unambiguous winding.
use super::{AnimationError, ClipTimeline, DVec3, Invalid, NonZeroU32};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RootMotion {
    /// Metres in the local space at the start of this interval.
    pub translation: [f64; 3],
    /// Radians about +Y, following the right-hand rule.
    pub yaw: f64,
}

fn rotate(v: DVec3, yaw: f64) -> DVec3 {
    if yaw == 0. {
        return v;
    }
    let (s, c) = yaw.sin_cos();
    DVec3::new(c * v.x + s * v.z, v.y, c * v.z - s * v.x)
}

impl RootMotion {
    pub const IDENTITY: Self = Self {
        translation: [0.; 3],
        yaw: 0.,
    };

    /// Apply the second motion in the frame reached by the first.
    pub fn then(self, next: Self) -> Self {
        let offset = rotate(next.translation.into(), self.yaw);
        Self {
            translation: (DVec3::from(self.translation) + offset).into(),
            yaw: self.yaw + next.yaw,
        }
    }

    /// Express a goal in the local frame of this transform.
    pub fn to(self, goal: Self) -> Self {
        Self {
            translation: rotate(
                DVec3::from(goal.translation) - DVec3::from(self.translation),
                -self.yaw,
            )
            .into(),
            yaw: goal.yaw - self.yaw,
        }
    }

    /// Blend increments in the same coordinate frame, preserving signed turns.
    pub fn lerp(self, other: Self, weight: f64) -> Self {
        Self {
            translation: DVec3::from(self.translation)
                .lerp(other.translation.into(), weight)
                .into(),
            yaw: self.yaw + (other.yaw - self.yaw) * weight,
        }
    }

    fn repeated(mut self, mut count: u128) -> Self {
        if self.yaw == 0. {
            return Self {
                translation: self.translation.map(|v| v * count as f64),
                yaw: 0.,
            };
        }
        let mut result = Self::IDENTITY;
        while count != 0 {
            if count & 1 != 0 {
                result = result.then(self);
            }
            count >>= 1;
            if count != 0 {
                self = self.then(self);
            }
        }
        result
    }
}

impl ClipTimeline {
    /// Cumulative radians at all frame boundaries, including the end of the loop.
    /// The translation curve is in clip-start space, not in each frame's axes.
    pub fn with_root_yaw(mut self, angles: Vec<f64>) -> Result<Self, AnimationError> {
        if self.frames.checked_add(1) != Some(angles.len())
            || angles[0] != 0.
            || angles.iter().any(|a| !a.is_finite())
        {
            return Err(Invalid("invalid root yaw curve"));
        }
        self.root.resize(angles.len(), RootMotion::IDENTITY);
        for (sample, angle) in self.root.iter_mut().zip(angles) {
            sample.yaw = angle;
        }
        Ok(self)
    }

    /// Includes negative phases produced by cyclic synchronization maps.
    pub fn phase_motion(&self, from: f64, to: f64) -> Result<RootMotion, AnimationError> {
        if !from.is_finite()
            || !to.is_finite()
            || to < from
            || (self.looping && from.abs().max(to.abs()) >= (1u64 << 53) as f64)
        {
            return Err(Invalid("invalid phase interval"));
        }
        if self.root.is_empty() || from == to {
            return Ok(RootMotion::IDENTITY);
        }
        let cursor = |phase: f64| {
            let (cycle, unit) = if self.looping {
                (phase.floor() as i64, phase.rem_euclid(1.))
            } else {
                (0, phase.clamp(0., 1.))
            };
            let frame = unit * self.frames as f64;
            (cycle, self.at_frame(frame as usize, frame.fract()))
        };
        let (a, p) = cursor(from);
        let (b, q) = cursor(to);
        Ok(self.between(p, q, (b - a) as u128))
    }

    pub fn motion_at_tick(&self, tick: u64, rate: NonZeroU32) -> RootMotion {
        self.displacement(tick.saturating_sub(1), tick, rate)
    }
    fn at_frame(&self, i: usize, fraction: f64) -> RootMotion {
        if i >= self.frames {
            return self.root[self.frames];
        }
        if fraction == 0. {
            return self.root[i];
        }
        self.root[i].lerp(self.root[i + 1], fraction)
    }
    fn between(&self, start: RootMotion, end: RootMotion, cycles: u128) -> RootMotion {
        if cycles == 0 {
            start.to(end)
        } else {
            start.to(self.root[self.frames].repeated(cycles).then(end))
        }
    }

    pub(super) fn displacement(&self, from: u64, to: u64, rate: NonZeroU32) -> RootMotion {
        if self.root.is_empty() || from == to {
            return RootMotion::IDENTITY;
        }
        let cursor = |tick: u64| {
            let units = u128::from(tick) * u128::from(self.hz.get());
            let divisor = u128::from(rate.get());
            let frame = units / divisor;
            if !self.looping && frame >= self.frames as u128 {
                return (0, self.root[self.frames]);
            }
            let i = (frame % self.frames as u128) as usize;
            (
                frame / self.frames as u128,
                self.at_frame(i, (units % divisor) as f64 / divisor as f64),
            )
        };
        let (a, p) = cursor(from);
        let (b, q) = cursor(to);
        self.between(p, q, b - a)
    }
}
