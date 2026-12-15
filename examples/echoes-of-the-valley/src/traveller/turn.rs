//! Steer the visible body with measured pelvis yaw. The capsule alone
//! consumes movement, including platform carry and authored roll travel.
use super::{MotionSet, Result, wrap};
use sashiko::animation::{LocalBuffer, PoseClip};
use std::{f32::consts::PI, sync::Arc};

struct Take {
    pose: Arc<PoseClip>,
    yaw: f64,
}

impl Take {
    fn new(motion: &MotionSet, name: &str, sign: f64) -> Result<Self> {
        let pose = motion.clip(name)?.clone();
        let yaw = pose.timeline().phase_motion(0., 1.)?.yaw;
        if pose.timeline().is_looping() || sign * yaw < 0.5 {
            return Err(format!("missing signed turn in {name}").into());
        }
        Ok(Self { pose, yaw })
    }
}

pub(super) struct Steering {
    turns: [Take; 2],
    spine: usize,
    chest: usize,
    neck: usize,
}

impl Steering {
    pub(super) fn load(motion: &MotionSet) -> Result<Self> {
        // Camera heading increases to the right. The rig's +Z yaw increases left.
        Ok(Self {
            turns: [
                Take::new(motion, "pivot_l", 1.)?,
                Take::new(motion, "pivot_r", -1.)?,
            ],
            spine: motion.endpoint("upper")?,
            chest: motion.endpoint("chest")?,
            neck: motion.endpoint("neck")?,
        })
    }
}

#[derive(Clone, Copy)]
struct Pivot {
    start: f32,
    angle: f32,
    tick: u8,
    length: u8,
}

#[derive(Default)]
pub(super) struct Turn {
    pivot: Option<Pivot>,
    lead: f32,
    lean: f32,
    pitch: f32,
    speed: f32,
}

impl Turn {
    pub(super) fn active(&self) -> bool {
        self.pivot.is_some()
    }

    pub(super) fn advance(
        &mut self,
        data: &Steering,
        heading: &mut f32,
        desired: f32,
        grounded: bool,
        rolling: bool,
        speed: f32,
    ) -> Result<()> {
        let error = wrap(desired - *heading);
        if rolling
            || !grounded
            || self.pivot.is_some_and(|p| {
                p.tick >= p.length || wrap(desired - p.start - p.angle).abs() > 0.4
            })
        {
            self.pivot = None;
        }
        if grounded && !rolling && self.pivot.is_none() && error.abs() > 0.82 {
            self.pivot = Some(Pivot {
                start: *heading,
                angle: error,
                tick: 0,
                length: ((error.abs() / PI * 22.).ceil() as u8).max(10),
            });
        }
        let previous = *heading;
        if let Some(p) = &mut self.pivot {
            p.tick += 1;
            let take = &data.turns[usize::from(p.angle > 0.)];
            let phase = f64::from(p.tick) / f64::from(p.length);
            let yaw = take.pose.timeline().phase_motion(0., phase)?.yaw;
            *heading = wrap(p.start + p.angle * (yaw / take.yaw) as f32);
        } else {
            let step = if rolling {
                error.clamp(-0.52, 0.52)
            } else {
                (error * 0.3).clamp(-0.16, 0.16)
            };
            *heading = wrap(previous + step);
        }
        let active = grounded && !rolling;
        let turn = wrap(*heading - previous);
        let lead = if active { error.clamp(-1., 1.) } else { 0. };
        let lean = if active {
            turn * (speed / 4.).min(1.)
        } else {
            0.
        };
        let pitch = if active {
            (speed - self.speed).clamp(-0.6, 0.6)
        } else {
            0.
        };
        self.lead += (lead - self.lead) * 0.32;
        self.lean += (lean - self.lean) * 0.32;
        self.pitch += (pitch - self.pitch) * 0.25;
        self.speed = speed;
        Ok(())
    }

    pub(super) fn pose(
        &self,
        data: &Steering,
        base: &LocalBuffer,
        local: &mut LocalBuffer,
    ) -> Result<()> {
        if let Some(p) = self.pivot {
            let take = &data.turns[usize::from(p.angle > 0.)];
            let phase = f64::from(p.tick) / f64::from(p.length);
            let weight = (PI * phase as f32).sin().max(0.) * (0.78 - self.speed.min(6.2) * 0.07);
            local.mix(&[
                (base.sample(), 1. - weight),
                (take.pose.sample_phase(phase)?, weight),
            ])?;
        } else {
            local.mix(&[(base.sample(), 1.)])?;
        }
        // Head and shoulders anticipate the pelvis. Bank into a turn and
        // counter the forward lean on braking, below the interaction layer.
        local.rotate_local(
            data.spine,
            [self.pitch * 0.23, -self.lead * 0.13, self.lean * 0.75],
        )?;
        local.rotate_local(data.chest, [0., -self.lead * 0.17, self.lean * 0.42])?;
        local.rotate_local(
            data.neck,
            [
                -self.pitch * 0.15 - (self.speed / 6.2).min(1.) * 0.21,
                -self.lead * 0.32,
                -self.lean * 0.5,
            ],
        )?;
        Ok(())
    }
}
