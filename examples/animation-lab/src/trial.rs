//! Approach a stone, lunge to a mark, or turn on the spot. The target
//! is fixed before playback. Physics always owns the resulting position.
use crate::{RATE, Result, lab::Actor};
use sashiko::{
    animation::{
        LocalBuffer, MotionWarp, PoseClip, RootMotion, WarpLimits, character::FootTarget, footing,
    },
    math::{Pose3, Rotation3, Vec3},
    physics::{Bodies, CapsuleMotor, PhysicsWorld},
};
use std::f64::consts::PI;

pub const MOVES: [&str; 3] = ["walk", "run", "turn"];

pub struct Trial<'a> {
    pub nominal: RootMotion,
    pub actual: RootMotion,
    pub goal: RootMotion,
    pub end: u64,
    pub warp: MotionWarp<'a>,
    blocked_at: Option<u64>,
    pub stone: Option<Vec3>,
    pub touch: Option<f32>,
    fingertip: usize,
    movement: &'a PoseClip,
    reach: &'a PoseClip,
    idle: &'a PoseClip,
    index: usize,
}

pub fn frame(root: RootMotion) -> Pose3 {
    Pose3::new(
        root.translation.map(|v| v as f32).into(),
        Rotation3::from_axis_angle(Vec3::Y, root.yaw as f32).unwrap(),
    )
}

impl<'a> Trial<'a> {
    pub fn new(actor: &mut Actor<'a>, index: usize, start: RootMotion) -> Result<Self> {
        if index < 2 {
            actor.select(MOVES[index])?;
        }
        let set = actor.set;
        let movement = set.clip(MOVES[index])?;
        let reach = set.clip("resonate")?;
        let end = movement.timeline().frames() as u64;
        let fingertip = set.endpoint("touch_l")?;
        let stone = (index == 0).then_some(Vec3::new(0.50, 1.246, 2.15));
        let goal = if let Some(stone) = stone {
            // Solve backwards from the finger position at the authored touch
            // marker. Height is fixed by the stone and the grounded capsule.
            let marker = reach
                .timeline()
                .markers()
                .iter()
                .find(|m| m.id == 3)
                .ok_or("missing reach marker")?;
            reach
                .sample_at(marker.frame as u64, RATE)
                .evaluate(&mut actor.pose)?;
            let yaw = 0.26;
            let point = stone
                - Rotation3::from_axis_angle(Vec3::Y, yaw)?.rotate_vector(actor.joint(fingertip));
            RootMotion {
                translation: [point.x().into(), start.translation[1], point.z().into()],
                yaw: yaw.into(),
            }
        } else if index == 1 {
            RootMotion {
                translation: [-0.34, start.translation[1], 1.84],
                yaw: -0.32,
            }
        } else {
            RootMotion {
                translation: start.translation,
                yaw: PI,
            }
        };
        let warp = MotionWarp::new(
            movement.timeline(),
            RATE,
            5..end,
            start.to(goal),
            WarpLimits {
                distance: 0.65,
                yaw: 0.85,
            },
        )?;
        Ok(Self {
            movement,
            reach,
            idle: set.clip("idle")?,
            end,
            index,
            stone,
            touch: None,
            fingertip,
            goal,
            warp,
            nominal: start,
            actual: start,
            blocked_at: None,
        })
    }

    pub fn blocked(&self) -> bool {
        self.blocked_at.is_some()
    }

    pub fn step(
        &mut self,
        tick: u64,
        motor: &CapsuleMotor,
        world: &PhysicsWorld,
        actor: &mut Actor<'_>,
        blend: &mut LocalBuffer,
    ) -> Result<()> {
        if tick > 0 && tick <= self.end {
            self.nominal = self
                .nominal
                .then(self.movement.timeline().motion_at_tick(tick, RATE));
        }
        if tick > 0 && tick <= self.end && !self.blocked() {
            let next = self.actual.then(self.warp.motion_at_tick(tick));
            let start = frame(self.actual).translation;
            let delta = frame(next).translation - start;
            let resolved = motor
                .resolve(world, start, delta, Bodies::Fixed)
                .translation;
            let error = delta - resolved;
            if error.x().hypot(error.z()) > 0.0001 {
                self.warp.cancel();
                self.blocked_at = Some(tick);
            }
            let position: [f32; 3] = (start + resolved).into();
            self.actual = RootMotion {
                translation: position.map(f64::from),
                yaw: next.yaw,
            };
        }
        actor.root = frame(self.actual);
        self.pose(tick, actor, blend, world)?;
        if let Some(distance) = self.contact_error(actor, tick) {
            self.touch = Some(distance);
        }
        Ok(())
    }

    fn pose(
        &self,
        tick: u64,
        actor: &mut Actor<'_>,
        blend: &mut LocalBuffer,
        world: &PhysicsWorld,
    ) -> Result<()> {
        // A block ends the action, not just the correction. Fade out from
        // the interrupted sample without playing the reach through the wall.
        let t = tick.min(self.blocked_at.unwrap_or(self.end));
        let movement = self.movement.sample_at(t, RATE);
        let lead = if self.index == 1 { 16 } else { 0 };
        let reach = self
            .reach
            .sample_at((tick + lead).saturating_sub(self.end), RATE);
        let reach_weight = if self.index == 2 || self.blocked() {
            0.
        } else {
            (1. - (self.end - t) as f32 / (lead + 12) as f32).max(0.)
        };
        let settle = self
            .blocked_at
            .unwrap_or(self.end + [34, 18, 0][self.index]);
        let elapsed = tick.saturating_sub(settle);
        let fade = (elapsed as f32 / 12.).min(1.);
        blend.mix(&[
            (movement, (1. - reach_weight) * (1. - fade)),
            (reach, reach_weight * (1. - fade)),
            (self.idle.sample_at(elapsed, RATE), fade),
        ])?;
        blend.sample().evaluate(&mut actor.pose)?;
        let phase = t as f64 / self.end as f64;
        let contacts = [actor.stance(0), actor.stance(1)];
        actor
            .feet
            .advance(&mut actor.pose, actor.root, |leg, point| {
                let planted = if self.blocked() || self.index == 2 {
                    // Preserve the authored pivot through the turn.
                    fade == 1.
                } else {
                    t == self.end || contacts[leg].contains(phase)
                };
                if planted {
                    footing::probe(world, point, 0.4, 0.4).map(FootTarget::Plant)
                } else {
                    None
                }
            })?;
        Ok(())
    }

    pub fn contact_error(&self, actor: &Actor<'_>, tick: u64) -> Option<f32> {
        if self.blocked() {
            return None;
        }
        let target = self.stone?;
        let elapsed = tick.checked_sub(self.end)?;
        self.reach
            .timeline()
            .events_at(elapsed, RATE)
            .find(|id| *id == 3)?;
        Some((actor.root.transform_point(actor.joint(self.fingertip)) - target).length())
    }

    pub fn error(&self) -> (f64, f64) {
        let d = self.actual.to(self.goal);
        let [x, y, z] = d.translation;
        (
            x.hypot(y).hypot(z),
            d.yaw.sin().atan2(d.yaw.cos()).to_degrees().abs(),
        )
    }
}
