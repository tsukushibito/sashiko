//! The same settled actor pose is used by replay, direct play and every rendering pass.
mod assets;
mod feet;
mod stop;
mod turn;

use crate::{dir, wrap};
use assets::assets;
use feet::{Stance, Stride};
use sashiko::space::MotionSettings;
use sashiko::{
    animation::{
        FootPlacement, LocalBuffer, MotionSet, PoseWorkspace,
        character::{Character, DirectionalPose, Notification, TravelState},
        footing::{self, FootTrack},
    },
    math::{Pose3, Rotation3, Vec3},
    physics::{ColliderId, PhysicsWorld},
    space::{MotionStep, RollStep, ThirdPerson},
};
use std::{num::NonZeroU32, sync::Arc};
use turn::Turn;

include!(concat!(env!("OUT_DIR"), "/traveller.rs"));
const DODGE: u32 = 1;
const RESONATE: u32 = 2;
// Fully deflected normal input jogs. A lighter stick reaches a walking
// cycle, then a measured easy run before the sprint pose takes over.
const WALK: f32 = 1.3;
const EASY_RUN: f32 = 2.05;
const RATE: NonZeroU32 = NonZeroU32::new(60).unwrap();

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Distinguish a short step down from a jump without stalling the stride clock.
struct Travel {
    grounded: bool,
    surface: bool,
    in_flight: bool,
    rolling: bool,
    planar: Vec3,
    speed: f32,
    vertical: f32,
}

pub struct Traveller {
    actor: Character,
    base: DirectionalPose,
    local: LocalBuffer,
    pose: PoseWorkspace,
    feet: FootPlacement<ColliderId>,
    stance: &'static [Stance; 2],
    tracks: [FootTrack; 2],
    stop: stop::Stop,
    heading: f32,
    turn: Turn,
    pose_speed: f32,
    stopped: u8,
    next_foot: Option<usize>,
    pub(crate) footprint: Option<Vec3>,
    pub(crate) resonance: f32,
    queued: bool,
    settled: bool,
    unsupported: u8,
}

impl Traveller {
    pub fn motions() -> &'static MotionSet {
        &assets().motion
    }
    pub(crate) fn roll() -> Arc<[RollStep]> {
        assets().roll.clone()
    }
    pub fn pose(&self) -> &PoseWorkspace {
        &self.pose
    }
    pub fn heading(&self) -> f32 {
        self.heading
    }
    pub fn feet(&self) -> &FootPlacement<ColliderId> {
        &self.feet
    }
    pub fn state(&self) -> TravelState {
        self.base.state()
    }
    pub fn tick(&self) -> u64 {
        self.actor.tick()
    }
    pub(super) fn preview(&mut self) {
        self.heading = -2.31;
    }

    pub(crate) fn new(heading: f32) -> Self {
        let a = assets();
        let rig = a.motion.rig();
        let skeleton = rig.skeleton();
        let mut pose = PoseWorkspace::all(skeleton);
        a.motion
            .clip("idle")
            .unwrap()
            .sample_at(0, RATE)
            .evaluate(&mut pose)
            .unwrap();
        Self {
            actor: Character::new(a.gait.restarted(), a.layers.clone()),
            base: DirectionalPose::new(a.field.clone(), RATE, 5),
            local: LocalBuffer::new(skeleton),
            pose,
            stance: &a.stance,
            tracks: [FootTrack::default(); 2],
            stop: stop::Stop::default(),
            feet: a.feet().expect("validated traveller legs"),
            heading,
            turn: Turn::default(),
            pose_speed: 0.,
            stopped: u8::MAX,
            next_foot: None,
            footprint: None,
            resonance: 0.,
            queued: false,
            settled: false,
            unsupported: 0,
        }
    }
    pub fn reset(&mut self, heading: f32) {
        self.actor.reset();
        self.base.reset();
        self.feet.reset();
        self.tracks = [FootTrack::default(); 2];
        self.stop = stop::Stop::default();
        self.heading = heading;
        self.turn = Turn::default();
        self.pose_speed = 0.;
        self.stopped = u8::MAX;
        self.footprint = None;
        self.next_foot = None;
        self.resonance = 0.;
        self.queued = false;
        self.settled = false;
        self.unsupported = 0;
    }

    /// Arm one step per gait marker and emit it at the first supported sole.
    /// The initial stance at phase zero precedes the first marker crossing.
    pub(crate) fn advance(
        &mut self,
        world: &PhysicsWorld,
        position: Vec3,
        motion: &ThirdPerson,
        resolved: MotionStep,
        resonate: bool,
    ) -> Result<bool> {
        let travel = self.travel(world, position, motion, resolved);
        let starting = self.stopped > 0 && travel.speed > 0.;
        let velocity = self.steer(&travel, motion.facing())?;
        let (phase, run) = self.advance_clock(
            &travel,
            starting,
            resolved.started_dodge,
            resonate,
            motion.facing(),
        )?;
        self.sample_pose(&travel, velocity, phase)?;
        let gait = Stride {
            phase,
            velocity,
            speed: travel.speed,
            sprint: run,
            stopped: self.stopped,
            walking: self.base.state() == TravelState::Ground,
            supported: travel.surface && !travel.rolling,
            drop: footing::drop_ahead(world, position, travel.planar, travel.speed),
        };
        self.place_feet(world, position, &gait)?;
        Ok(self.emit_step(travel.speed))
    }

    fn travel(
        &mut self,
        world: &PhysicsWorld,
        position: Vec3,
        motion: &ThirdPerson,
        resolved: MotionStep,
    ) -> Travel {
        let grounded = motion.support().is_some();
        self.settled |= grounded;
        // The starting capsule settles a few centimetres onto the floor.
        // Brief loss of support on a seam is not a jump either.
        let rising = resolved.travel.y() > 0.;
        self.unsupported = if grounded {
            0
        } else {
            self.unsupported.saturating_add(1)
        };
        // A capsule may lose support briefly as it rolls off a tread.
        // Keep the stride clock running over a walkable drop. Rising or
        // sustained flight must always keep the jump and landing takes.
        let stepping = !grounded
            && self.settled
            && !rising
            && self.unsupported <= 9
            && sashiko::animation::FootSupport::cast(world, position, 0.04, 0.36).is_some();
        let walking_surface = grounded || stepping;
        let in_flight = self.settled && !walking_surface && (rising || self.unsupported > 2);
        let rolling = motion.rolling() > 0;
        let planar = Vec3::new(resolved.travel.x(), 0., resolved.travel.z()) * RATE.get() as f32;
        self.stop.observe(planar);
        let length = planar.length();
        let speed = if walking_surface && !rolling && length > 0.1 {
            length
        } else {
            0.
        };
        Travel {
            grounded,
            surface: walking_surface,
            in_flight,
            rolling,
            planar,
            speed,
            vertical: resolved.travel.y() * RATE.get() as f32,
        }
    }

    fn steer(&mut self, travel: &Travel, facing: f32) -> Result<[f32; 2]> {
        let Travel {
            speed,
            grounded,
            rolling,
            planar,
            ..
        } = *travel;
        let steering = &assets().steering;
        self.turn.advance(
            steering,
            &mut self.heading,
            facing,
            grounded,
            rolling,
            speed,
        )?;
        let forward = dir(self.heading);
        self.stopped = if speed == 0. && grounded && !rolling && !self.turn.active() {
            self.stopped.saturating_add(1)
        } else {
            0
        };
        let velocity = if speed > 0. {
            [planar.dot(Vec3::Y.cross(forward)), planar.dot(forward)]
        } else {
            [0.; 2]
        };
        Ok(velocity)
    }

    fn advance_clock(
        &mut self,
        travel: &Travel,
        starting: bool,
        started_dodge: bool,
        resonate: bool,
        facing: f32,
    ) -> Result<(f64, f32)> {
        let Travel {
            speed,
            rolling,
            planar,
            ..
        } = *travel;
        // Resonance may be accepted during the last nine gameplay roll ticks.
        // Play that reach when the full-body slot releases.
        self.queued |= resonate;
        let requests: &[u32] = if started_dodge {
            self.feet.reset();
            &[DODGE]
        } else if !rolling && std::mem::take(&mut self.queued) {
            &[RESONATE]
        } else {
            &[]
        };
        let mut events = [Notification::MovementMarker(0); 8];
        self.actor
            .set_stride_scale(Stride::scale(planar, dir(facing)))?;
        let result = self
            .actor
            .advance(self.actor.tick() + 1, speed, requests, &mut events)?;
        let (phase, _, run) = self.actor.locomotion().sample();
        self.resonance = (self.resonance - 1. / 12.).max(0.);
        if starting {
            self.next_foot = Some(usize::from(phase >= 0.5));
        }
        for event in &events[..result.notifications] {
            match event {
                Notification::MovementMarker(id @ (1 | 2)) => {
                    self.next_foot = Some((*id - 1) as usize)
                }
                Notification::ActionMarker(_, 3) => self.resonance = 1.,
                _ => {}
            }
        }
        Ok((phase, run))
    }

    fn sample_pose(&mut self, travel: &Travel, velocity: [f32; 2], phase: f64) -> Result<()> {
        let Travel {
            speed,
            vertical,
            in_flight,
            ..
        } = *travel;
        // The capsule slows abruptly while rolling up a riser. Ease the
        // return toward idle so a raised foot cannot collapse mid-swing.
        // Distance, marker timing and the move direction stay unchanged.
        let mut pose_velocity = velocity;
        self.pose_speed = if speed > 0. && vertical > 0.04 {
            let eased = speed.max(self.pose_speed.min(WALK) - 0.12);
            pose_velocity = velocity.map(|v| v * (eased / speed));
            eased
        } else {
            speed
        };
        let base = self
            .base
            .advance(pose_velocity, !in_flight, vertical, phase)?;
        self.turn.pose(&assets().steering, base, &mut self.local)?;
        self.actor.apply_layers(&mut self.local)?;
        self.local.sample().evaluate(&mut self.pose)?;
        Ok(())
    }

    fn place_feet(&mut self, world: &PhysicsWorld, position: Vec3, gait: &Stride) -> Result<()> {
        let facing = Rotation3::from_axis_angle(Vec3::Y, std::f32::consts::PI - self.heading)?;
        let frame = Pose3::new(position, facing);
        let footbases = self
            .stance
            .each_ref()
            .map(|s| s.footbase(&self.pose, frame, gait));
        self.feet.advance(&mut self.pose, frame, |leg, p| {
            footbases[leg].as_ref()?.target(
                p,
                world,
                &mut self.tracks[leg],
                self.stop.placement(leg, position),
            )
        })?;
        Ok(())
    }

    fn emit_step(&mut self, speed: f32) -> bool {
        self.footprint = None;
        if speed == 0. {
            self.next_foot = None;
        } else if let Some(index) = self.next_foot
            && let Some(foot) = self.feet.feet().nth(index)
            && foot.target.is_some()
        {
            self.footprint = Some(foot.sole);
            self.next_foot = None;
        }
        self.footprint.is_some()
    }
}

#[cfg(all(test, feature = "memory-profiling"))]
mod measure;

#[cfg(test)]
mod tests;
