//! Approach a stone, lunge to a mark, or turn on the spot. The target
//! is fixed before playback. Physics always owns the resulting position.
use crate::{RATE, Result, lab::Actor};
use sashiko::{
    animation::{
        LocalBuffer, MotionSet, MotionWarp, PoseClip, PoseWorkspace, RootMotion, WarpLimits,
    },
    math::{Pose3, Rotation3, Vec3},
    physics::{Bodies, CapsuleMotor, PhysicsWorld},
};
use std::f64::consts::PI;

pub struct Trial<'a> {
    pub nominal: RootMotion,
    pub actual: RootMotion,
    pub goal: RootMotion,
    pub end: u64,
    pub warp: MotionWarp<'a>,
    pub blocked: bool,
    pub stone: Option<Vec3>,
    pub touch: Option<f32>,
    fingertip: usize,
    movement: &'a PoseClip,
    reach: &'a PoseClip,
    index: usize,
}

pub fn frame(root: RootMotion) -> Pose3 {
    Pose3::new(
        root.translation.map(|v| v as f32).into(),
        Rotation3::from_axis_angle(Vec3::Y, root.yaw as f32).unwrap(),
    )
}

impl<'a> Trial<'a> {
    pub fn new(set: &'a MotionSet, index: usize) -> Result<Self> {
        let movement = set.clip(["walk", "run", "turn"][index])?;
        let reach = set.clip("resonate")?;
        let end = movement.timeline().frames() as u64;
        let fingertip = set
            .rig()
            .joint("middle_03_l")
            .ok_or("missing contact joint")?;
        let stone = (index == 0).then_some(Vec3::new(0.50, 1.243, 2.15));
        let goal = if let Some(stone) = stone {
            // Solve backwards from the finger position at the authored touch
            // marker. Height is fixed by the stone and the grounded capsule.
            let marker = reach
                .timeline()
                .markers()
                .first()
                .ok_or("missing reach marker")?;
            let mut pose = PoseWorkspace::subset(set.rig().skeleton(), &[fingertip])?;
            reach
                .sample_at(marker.frame as u64, RATE)
                .evaluate(&mut pose)?;
            let [x, y, z, _] = pose.joint(fingertip).unwrap()[3];
            let yaw = 0.26;
            let point =
                stone - Rotation3::from_axis_angle(Vec3::Y, yaw)?.rotate_vector(Vec3::new(x, y, z));
            RootMotion {
                translation: [point.x().into(), 0., point.z().into()],
                yaw: yaw.into(),
            }
        } else if index == 1 {
            RootMotion {
                translation: [-0.34, 0., 1.84],
                yaw: -0.32,
            }
        } else {
            RootMotion {
                translation: [0.; 3],
                yaw: PI,
            }
        };
        let warp = MotionWarp::new(
            movement.timeline(),
            RATE,
            5..end,
            goal,
            WarpLimits {
                distance: 0.65,
                yaw: 0.85,
            },
        )?;
        Ok(Self {
            movement,
            reach,
            end,
            index,
            stone,
            touch: None,
            fingertip,
            goal,
            warp,
            nominal: RootMotion::IDENTITY,
            actual: RootMotion::IDENTITY,
            blocked: false,
        })
    }

    pub fn step(
        &mut self,
        tick: u64,
        motor: &CapsuleMotor,
        world: &PhysicsWorld,
        actor: &mut Actor<'_>,
        blend: &mut LocalBuffer,
    ) -> Result<()> {
        let t = tick.min(self.end);
        if tick > 0 && tick <= self.end {
            self.nominal = self
                .nominal
                .then(self.movement.timeline().motion_at_tick(tick, RATE));
            let next = self.actual.then(self.warp.motion_at_tick(tick));
            let start = frame(self.actual).translation;
            let delta = frame(next).translation - start;
            let resolved = motor
                .resolve(world, start, delta, Bodies::Fixed)
                .translation;
            let error = delta - resolved;
            if error.x().hypot(error.z()) > 0.0001 {
                self.warp.cancel();
                self.blocked = true;
            }
            let position: [f32; 3] = (start + resolved).into();
            self.actual = RootMotion {
                translation: position.map(f64::from),
                yaw: next.yaw,
            };
        }
        actor.root = frame(self.actual);
        let movement = self.movement.sample_at(t, RATE);
        if self.index == 2 {
            movement.evaluate(&mut actor.pose)?;
        } else {
            let lead = if self.index == 0 { 0 } else { 16 };
            let reach = self
                .reach
                .sample_at((tick + lead).saturating_sub(self.end), RATE);
            let fade = (1. - (self.end - t) as f32 / (lead + 12) as f32).max(0.);
            blend.mix(&[(movement, 1. - fade), (reach, fade)])?;
            blend.sample().evaluate(&mut actor.pose)?;
        }
        if let Some(distance) = self.contact_error(actor, tick) {
            self.touch = Some(distance);
        }
        Ok(())
    }

    pub fn contact_error(&self, actor: &Actor<'_>, tick: u64) -> Option<f32> {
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
