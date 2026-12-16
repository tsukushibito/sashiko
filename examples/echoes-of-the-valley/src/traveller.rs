//! The same settled actor pose is used by replay, direct play and every rendering pass.
mod assets;
mod balance;
mod feet;
mod stop;
mod transitions;
mod turn;

use crate::{dir, wrap};
use assets::assets;
use balance::{Balance, Floor};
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

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn local_vector(vector: Vec3, heading: f32) -> Vec3 {
    let forward = dir(heading);
    Vec3::new(
        vector.dot(Vec3::Y.cross(forward)),
        vector.y(),
        vector.dot(forward),
    )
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
    balance: Balance,
    pose_speed: f32,
    stopped: u8,
    next_foot: Option<usize>,
    sounded: [bool; 2],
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

    fn idle(pose: &mut PoseWorkspace) {
        Self::motions()
            .clip("idle")
            .unwrap()
            .sample_at(0, RATE)
            .evaluate(pose)
            .expect("prepared idle on the traveller rig");
    }

    pub(crate) fn new(heading: f32) -> Self {
        let a = assets();
        let skeleton = a.motion.rig().skeleton();
        let mut pose = PoseWorkspace::all(skeleton);
        Self::idle(&mut pose);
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
            balance: Balance::default(),
            pose_speed: 0.,
            stopped: u8::MAX,
            next_foot: None,
            sounded: [false; 2],
            footprint: None,
            resonance: 0.,
            queued: false,
            settled: false,
            unsupported: 0,
        }
    }
    pub fn reset(&mut self, heading: f32) {
        // The first search after respawning must not see the pre-reset pose.
        Self::idle(&mut self.pose);
        self.actor.reset();
        self.base.reset();
        self.feet.reset();
        self.tracks = [FootTrack::default(); 2];
        self.stop = stop::Stop::default();
        self.heading = heading;
        self.turn = Turn::default();
        self.balance = Balance::default();
        self.pose_speed = 0.;
        self.stopped = u8::MAX;
        self.footprint = None;
        self.next_foot = None;
        self.sounded = [false; 2];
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
        let velocity = self.steer(&travel, motion)?;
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
        // A released capsule can still roll slowly down the edge it stopped
        // against. Don't switch back to a backwards gait on that residual
        // motion or restart a climb when the toe next brushes the riser.
        let settling = motion.desired_velocity() == Vec3::ZERO
            && !self.stop.planned()
            && !rising
            && length < 0.40;
        let speed = if walking_surface && !rolling && length > 0.1 && !settling {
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

    fn steer(&mut self, travel: &Travel, motion: &ThirdPerson) -> Result<[f32; 2]> {
        let Travel {
            speed,
            grounded,
            rolling,
            planar,
            ..
        } = *travel;
        self.turn.advance(
            &mut self.heading,
            &self.pose,
            motion,
            travel,
            self.balance.support,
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
        let alignment = self.turn.alignment();
        if let Some((phase, landing)) = alignment {
            self.actor.align_stride(phase)?;
            self.next_foot = Some(landing);
        }
        self.actor
            .set_stride_scale(Stride::scale(planar, dir(facing)))?;
        let result = self
            .actor
            .advance(self.actor.tick() + 1, speed, requests, &mut events)?;
        let (phase, _, run) = self.actor.locomotion().sample();
        self.resonance = (self.resonance - 1. / 12.).max(0.);
        // At spawn the first supporting leg has not landed yet. From an
        // established idle stance only the moving leg makes a new sound.
        if starting && (alignment.is_none() || self.feet.feet().all(|f| f.target.is_none())) {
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
        if self.turn.leaving_stride() {
            self.next_foot = None;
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
        let height = self.local.translation(0).unwrap()[1];
        let offset = self
            .balance
            .advance(travel, self.turn.residual, height, self.turn.transfer());
        self.local
            .translate_local(0, local_vector(offset, self.heading).to_array())?;
        self.local.sample().evaluate(&mut self.pose)?;
        Ok(())
    }

    fn place_feet(&mut self, world: &PhysicsWorld, position: Vec3, gait: &Stride) -> Result<()> {
        let facing = Rotation3::from_axis_angle(Vec3::Y, std::f32::consts::PI - self.heading)?;
        let frame = Pose3::new(position, facing);
        let mut footbases = self
            .stance
            .each_ref()
            .map(|s| s.footbase(&self.pose, frame, gait));
        let mut floors = [Floor::default(); 2];
        self.feet.advance(&mut self.pose, frame, |leg, p| {
            let foot = footbases[leg].as_mut()?;
            if gait.supported && !self.stop.planned() {
                self.turn.foot(leg, foot, p - position);
                self.balance.swing(
                    leg,
                    p - position,
                    foot,
                    self.turn.active().then(|| frame.transform_vector(Vec3::X)),
                );
                if let Some(rest) = &mut foot.rest {
                    rest.trailing = leg == self.balance.rear;
                    rest.yaw = assets().rest.yaw[leg];
                }
            }
            foot.clearance += self.stance[leg].sole_clearance(foot.weight);
            let target = foot.target(
                p,
                world,
                &mut self.tracks[leg],
                self.stop.placement(leg, position),
            )?;
            floors[leg].observe(target);
            Some(target)
        })?;
        if gait.supported {
            for (track, foot) in self.tracks.iter_mut().zip(self.feet.feet()) {
                track.placed(foot.sole);
            }
            self.balance
                .observe(&self.pose, frame, &self.feet, floors, self.stopped);
        }
        Ok(())
    }

    fn emit_step(&mut self, speed: f32) -> bool {
        self.footprint = None;
        if speed == 0. {
            self.next_foot = None;
        }
        for (index, foot) in self.feet.feet().enumerate() {
            if foot.target.is_none() {
                self.sounded[index] = false;
            } else if self.next_foot == Some(index) {
                // A one-shot landing and the next loop marker may describe
                // the same pin. Only lift-off can arm this foot again.
                if !self.sounded[index] {
                    self.footprint = Some(foot.sole);
                    self.sounded[index] = true;
                }
                self.next_foot = None;
            }
        }
        self.footprint.is_some()
    }
}

#[cfg(all(test, feature = "memory-profiling"))]
mod measure;

#[cfg(test)]
mod tests;
