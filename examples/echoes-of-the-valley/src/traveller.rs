//! The same settled actor pose is used by replay, direct play and every rendering pass.
mod feet;
mod stop;
mod turn;

use feet::{Stance, Stride, Track};

use crate::{dir, wrap};
use sashiko::{
    animation::{
        AnimationLibrary, FootPlacement, JointMask, LegChain, LocalBuffer, MotionManifest,
        MotionSet, PlantSettings, PoseWorkspace,
        character::{
            Action, ActionClip, ActionSet, AirClips, Character, DirectionalPose, DirectionalSet,
            Gaits, Interrupt, Locomotion, Notification, Slot, TravelState,
        },
    },
    math::{Pose3, Rotation3, Vec3},
    physics::{ColliderId, PhysicsWorld},
    space::{MotionSettings, MotionStep, RollStep, ThirdPerson},
};
use std::{
    num::NonZeroU32,
    sync::{Arc, OnceLock},
};
use turn::{Steering, Turn};

include!(concat!(env!("OUT_DIR"), "/traveller.rs"));
const DODGE: u32 = 1;
const RESONATE: u32 = 2;
// Fully deflected normal input jogs. A lighter stick reaches a walking
// cycle, then a measured easy run before the sprint pose takes over.
const WALK: f32 = 1.3;
const EASY_RUN: f32 = 2.05;
const RATE: NonZeroU32 = NonZeroU32::new(60).unwrap();

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Assets {
    motion: MotionSet,
    steering: Steering,
    gaits: Arc<Gaits>,
    field: Arc<DirectionalSet>,
    layers: Arc<ActionSet>,
    legs: [LegChain; 2],
    stance: [Stance; 2],
    roll: Arc<[RollStep]>,
}

static SET: OnceLock<Assets> = OnceLock::new();
const SAMPLE_LIMIT: usize = 100_000;

fn assets() -> &'static Assets {
    SET.get_or_init(|| {
        // Opt into the same local model in isolated test and profiling processes.
        #[cfg(test)]
        if let Some(folder) = std::env::var_os("SASHIKO_TEST_TRAVELLER") {
            return Assets::playable(std::path::Path::new(&folder)).expect("prepared Mixamo model");
        }
        Assets::simulation()
            .and_then(Assets::load)
            .expect("validated simulation clips")
    })
}

impl Assets {
    fn simulation() -> Result<MotionSet> {
        AnimationLibrary::new(SAMPLE_LIMIT).prepare(
            &MotionManifest::parse(include_bytes!(concat!(env!("OUT_DIR"), "/traveller.json")))?,
            &[],
            embedded,
        )
    }

    #[cfg(any(test, all(windows, feature = "desktop")))]
    fn playable(folder: &std::path::Path) -> Result<Self> {
        let reference = Self::simulation()?;
        let names = reference.names().collect::<Vec<_>>();
        let motion =
            AnimationLibrary::new(SAMPLE_LIMIT).open(&folder.join("traveller.json"), &names)?;
        if motion.rig().joint("mixamorig:Hips") != Some(0) {
            return Err("expected a locally prepared Mixamo traveller".into());
        }
        // Validate the gameplay clock once, before publishing the set. Retargeting
        // can change limb lengths and root travel, never dodge distance or events.
        for name in names {
            let expected = reference.clip(name)?.timeline();
            let actual = motion.clip(name)?.timeline();
            if actual.sample_rate() != RATE
                || actual.frames() != expected.frames()
                || actual.is_looping() != expected.is_looping()
                || actual.markers() != expected.markers()
                || actual.sync_markers() != expected.sync_markers()
                || (name == "evade"
                    && (1..=expected.frames() as u64).any(|t| {
                        actual.motion_at_tick(t, RATE) != expected.motion_at_tick(t, RATE)
                    }))
            {
                return Err(format!("incompatible traveller timeline: {name}").into());
            }
        }
        Self::load(motion)
    }

    fn load(motion: MotionSet) -> Result<Self> {
        let settings = MotionSettings::default();
        let rig = motion.rig();
        let skeleton = rig.skeleton();
        let spine = motion.endpoint("upper")?;
        let mut upper = vec![0.; skeleton.joint_count()];
        for (i, &p) in skeleton.parents().iter().enumerate() {
            if i == spine || p.is_some_and(|parent| upper[parent] > 0.) {
                upper[i] = 1.;
            }
        }
        upper[spine] = 0.5;
        let walk = motion.clip("stroll")?;
        let sprint = motion.clip("sprint")?;
        let gaits = Gaits::from_clips(
            walk.clone(),
            Some(sprint.clone()),
            EASY_RUN,
            settings.run,
            RATE,
        )?;
        let fast = settings.run;
        let field = DirectionalSet::new(
            walk.timeline(),
            vec![
                ([0., 0.], motion.clip("idle")?.clone()),
                ([0., WALK], walk.clone()),
                ([WALK, 0.], motion.clip("left")?.clone()),
                ([0., -WALK], motion.clip("back")?.clone()),
                ([-WALK, 0.], motion.clip("right")?.clone()),
                ([0., EASY_RUN], motion.clip("run")?.clone()),
                ([fast, 0.], motion.clip("strafe_l")?.clone()),
                ([0., -fast], motion.clip("retreat")?.clone()),
                ([-fast, 0.], motion.clip("strafe_r")?.clone()),
                ([0., fast], sprint.clone()),
            ],
            vec![
                [0, 1, 2],
                [0, 2, 3],
                [0, 3, 4],
                [0, 4, 1],
                [1, 5, 2],
                [1, 4, 5],
                [2, 5, 6],
                [4, 8, 5],
                [5, 9, 6],
                [5, 8, 9],
                [2, 6, 3],
                [3, 6, 7],
                [3, 7, 8],
                [3, 8, 4],
            ],
            Some(AirClips {
                takeoff: motion.clip("rise")?.clone(),
                descent: motion.clip("descend")?.clone(),
                landing_speed: 6.4,
                // Keep the reach before touchdown. The full impact take
                // crouches nearly half a metre in five ticks on this rig.
                landing_weight: 0.45,
                landing: motion.clip("impact")?.clone(),
            }),
        )?;
        let roll = motion.clip("evade")?;
        let layers = ActionSet::new(vec![
            Action {
                id: DODGE,
                clip: ActionClip::Posed {
                    clip: roll.clone(),
                    mask: JointMask::new(skeleton, vec![1.; skeleton.joint_count()])?,
                },
                priority: 2,
                slot: Slot::Full,
                interrupt: None,
                fade_ticks: 4,
            },
            Action {
                id: RESONATE,
                clip: ActionClip::Additive {
                    clip: motion.clip("resonate")?.clone(),
                    mask: JointMask::new(skeleton, upper)?,
                },
                priority: 1,
                slot: Slot::Upper,
                interrupt: Some(Interrupt {
                    window: 0..u64::MAX,
                    restart: true,
                }),
                fade_ticks: 5,
            },
        ])?;
        // Only the capsule consumes this motion. The posed model stays in place.
        let timeline = roll.timeline();
        debug_assert_eq!(timeline.sample_rate(), RATE);
        let roll = (1..=timeline.frames())
            .map(|t| {
                let m = timeline.motion_at_tick(t as u64, RATE);
                RollStep {
                    left: m.translation[0] as f32,
                    forward: m.translation[2] as f32,
                    yaw: m.yaw as f32,
                }
            })
            .collect();
        let legs = [
            LegChain::from_chain(rig, motion.chain("leg_l")?, Vec3::Z)?,
            LegChain::from_chain(rig, motion.chain("leg_r")?, Vec3::Z)?,
        ];
        if motion.chain("body")?.first() != Some(&0) || legs[0].tip == legs[1].tip {
            return Err("invalid pelvis or foot bindings".into());
        }
        let left = Stance::load(&motion, legs[0].tip, "toe_l")?;
        let right = Stance::load(&motion, legs[1].tip, "toe_r")?;
        let prepared = Self {
            steering: Steering::load(&motion)?,
            motion,
            gaits,
            field,
            layers,
            legs,
            stance: [left, right],
            roll,
        };
        // Check the leg hierarchy and bind transforms while the imported set
        // can still fail to load. Every actor gets independent foot anchors.
        prepared.feet()?;
        Ok(prepared)
    }

    fn feet(&self) -> Result<FootPlacement<ColliderId>> {
        Ok(FootPlacement::new(
            self.motion.rig(),
            PlantSettings {
                pelvis: 0,
                max_shift: 0.20,
                // Keep the authored spine angle when the support foot changes.
                max_tilt: 0.,
                max_lock_distance: 0.43,
                release_ticks: 4,
            },
            &self.legs,
        )?)
    }
}

pub struct Traveller {
    actor: Character,
    base: DirectionalPose,
    local: LocalBuffer,
    pose: PoseWorkspace,
    feet: FootPlacement<ColliderId>,
    stance: &'static [Stance; 2],
    tracks: [Track; 2],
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
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn prepare(root: &std::path::Path) -> Result<()> {
        let folder = root.join("traveller");
        let assets = Assets::playable(&folder).map_err(|error| {
            format!("Erika Archer is required. Run prepare_traveller.py --mixamo-fbx <FBX> --assets \"{}\".\n{error}", root.display())
        })?;
        SET.set(assets)
            .map_err(|_| "traveller already initialized".into())
    }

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
            actor: Character::new(
                Locomotion::new(a.gaits.clone())
                    .with_stride(&[
                        (0., 0.32),
                        (WALK, 1.40),
                        (EASY_RUN, 1.65),
                        (MotionSettings::default().walk, 2.38),
                        (MotionSettings::default().run, 4.0),
                    ])
                    .unwrap(),
                a.layers.clone(),
            ),
            base: DirectionalPose::new(a.field.clone(), RATE, 5),
            local: LocalBuffer::new(skeleton),
            pose,
            stance: &a.stance,
            tracks: [Track::default(); 2],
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
        self.tracks = [Track::default(); 2];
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
        let speed = if walking_surface && !rolling && planar.length() > 0.1 {
            planar.length()
        } else {
            0.
        };
        let steering = &assets().steering;
        let starting = self.stopped > 0 && speed > 0.;
        self.turn.advance(
            steering,
            &mut self.heading,
            motion.movement_facing(),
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
        // Resonance may be accepted during the last nine gameplay roll ticks.
        // Play that reach when the full-body slot releases.
        self.queued |= resonate;
        let requests: &[u32] = if resolved.started_dodge {
            self.feet.reset();
            &[DODGE]
        } else if !rolling && std::mem::take(&mut self.queued) {
            &[RESONATE]
        } else {
            &[]
        };
        let mut events = [Notification::MovementMarker(0); 8];
        self.actor
            .set_stride_scale(Stride::scale(planar, dir(motion.movement_facing())))?;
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
        let vertical = resolved.travel.y() * RATE.get() as f32;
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
        self.turn.pose(steering, base, &mut self.local)?;
        self.actor.apply_layers(&mut self.local)?;
        self.local.sample().evaluate(&mut self.pose)?;
        let facing = Rotation3::from_axis_angle(Vec3::Y, std::f32::consts::PI - self.heading)?;
        let frame = Pose3::new(position, facing);
        let gait = Stride {
            phase,
            velocity,
            speed,
            sprint: run,
            stopped: self.stopped,
            walking: self.base.state() == TravelState::Ground,
            supported: walking_surface && !rolling,
            drop: feet::drop_ahead(world, position, planar, speed),
        };
        let footbases = self
            .stance
            .each_ref()
            .map(|s| s.footbase(&self.pose, frame, &gait));
        self.feet.advance(&mut self.pose, frame, |leg, p| {
            footbases[leg].as_ref()?.target(
                p,
                world,
                &mut self.tracks[leg],
                self.stop.placement(leg, position),
            )
        })?;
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
        Ok(self.footprint.is_some())
    }
}

#[cfg(all(test, feature = "memory-profiling"))]
mod measure;

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko::{
        physics::{BodyKind, CapsuleMotor},
        space::MotionInput,
    };

    pub(super) fn level_ground() -> Result<(PhysicsWorld, ThirdPerson)> {
        ground(0.)
    }

    fn ground(pitch: f32) -> Result<(PhysicsWorld, ThirdPerson)> {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let slope = Rotation3::from_axis_angle(Vec3::X, pitch)?;
        world.add_box(
            Pose3::new(slope.rotate_vector(-Vec3::Y), slope),
            Vec3::new(100., 1., 100.),
            BodyKind::Fixed,
        )?;
        let driver = ThirdPerson::new(
            CapsuleMotor::new(0.32, 1.78, 0.38, 0.85, 0.36)?,
            0.,
            MotionSettings::default(),
            Traveller::roll(),
        )?;
        Ok((world, driver))
    }

    #[test]
    fn desktop_rejects_a_missing_local_model() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(Assets::playable(&root.join("no-traveller-here")).is_err());
    }

    #[test]
    fn stride_rates_turn_and_stop_use_resolved_travel() -> Result<()> {
        let (world, mut driver) = level_ground()?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut tick = |actor: &mut Traveller, forward, sprint| -> Result<()> {
            let input = MotionInput {
                axes: [0., forward],
                sprint,
                ..Default::default()
            };
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, delta, false)?;
            if forward == 0. {
                let gap = boot_gap(actor, &world, position)?;
                assert!(gap > -0.008, "braking with boot gap {gap}");
            }
            Ok(())
        };
        for (axis, sprint, clip) in [
            (WALK / 3.3, false, "stroll"),
            (1., false, "run"),
            (1., true, "sprint"),
        ] {
            for _ in 0..45 {
                tick(&mut actor, axis, sprint)?;
            }
            let phase = actor.actor.locomotion().sample().0;
            tick(&mut actor, axis, sprint)?;
            let delta = (actor.actor.locomotion().sample().0 - phase).rem_euclid(1.);
            let speed = delta * Traveller::motions().clip(clip)?.timeline().frames() as f64;
            assert!((0.8..=1.25).contains(&speed), "{clip} {speed}x");
        }
        let mut yaw = actor.heading();
        for i in 0..26 {
            tick(&mut actor, -1., false)?;
            let next = actor.heading();
            assert!(wrap(next - yaw).abs() < 0.25);
            if i == 9 {
                assert!((0.75..2.).contains(&next.abs()));
            }
            yaw = next;
        }
        assert!(yaw.abs() > 3.1);
        for _ in 0..25 {
            tick(&mut actor, 0., false)?;
        }
        let feet = actor.feet().feet().collect::<Vec<_>>();
        assert!(feet.iter().all(|f| f.target.is_some() && !f.limited));
        assert!((feet[0].sole.z() - feet[1].sole.z()).abs() < 0.15);
        assert!(actor.footprint.is_none());
        assert!(feet.iter().all(|f| f.sole.y().abs() < 0.01));
        Ok(())
    }

    #[test]
    fn walk_keeps_its_vertical_arc_across_foot_changes_and_the_loop_seam() -> Result<()> {
        for slope in [-0.075, 0., 0.075] {
            let (world, mut driver) = ground(slope)?;
            let mut actor = Traveller::new(0.);
            let mut position = Vec3::ZERO;
            let mut previous = None;
            let mut steps = 0;
            for tick in 0..260 {
                let input = MotionInput {
                    axes: [0., WALK / 3.3],
                    ..Default::default()
                };
                let delta = driver.step(&world, &mut position, input, None, |_| true);
                let step = actor.advance(&world, position, &driver, delta, false)?;
                if tick < 60 {
                    continue;
                }
                steps += usize::from(step);
                let feet = actor.feet();
                assert!(feet.body_tilt() < 0.001);
                assert!(feet.pelvis_shift().abs() < 0.001);
                let y = actor.pose().joint(0).unwrap()[3][1];
                if let Some(last) = previous {
                    let dy: f32 = y - last;
                    assert!(dy.abs() < 0.008, "slope {slope} tick {tick} hip delta {dy}");
                }
                previous = Some(y);
            }
            assert!(steps >= 5, "slope {slope} steps {steps}");
        }
        Ok(())
    }

    #[test]
    fn walking_rolls_onto_both_forefeet_without_snapping_to_the_slope() -> Result<()> {
        for slope in [-0.095, 0., 0.095] {
            let (world, mut driver) = ground(slope)?;
            let mut actor = Traveller::new(0.);
            let mut position = Vec3::ZERO;
            let mut previous = [0.; 2];
            let mut locked = [false; 2];
            let mut landings = [0; 2];
            for tick in 0..340 {
                let input = MotionInput {
                    axes: [0., WALK / 3.3],
                    ..Default::default()
                };
                let delta = driver.step(&world, &mut position, input, None, |_| true);
                actor.advance(&world, position, &driver, delta, false)?;
                let phase = actor.actor.locomotion().sample().0;
                for (leg, foot) in actor.feet().feet().enumerate() {
                    let stance = &actor.stance[leg];
                    let ankle = actor.pose().joint(assets().legs[leg].tip).unwrap()[3];
                    let toe = actor.pose().joint(stance.toe).unwrap()[3];
                    let pitch =
                        (toe[1] - ankle[1]).atan2((toe[0] - ankle[0]).hypot(toe[2] - ankle[2]));
                    let planted = foot.target.is_some();
                    if tick >= 60 && (phase - stance.heel.start).rem_euclid(1.) < 0.18 {
                        let change: f32 = pitch - previous[leg];
                        assert!(
                            change.abs() < 0.14,
                            "slope {slope} tick {tick} leg {leg} pitch delta {change}"
                        );
                        if planted && !locked[leg] {
                            assert!(stance.forefoot.contains(phase));
                            landings[leg] += 1;
                        }
                    }
                    previous[leg] = pitch;
                    locked[leg] = planted;
                }
            }
            assert!(
                landings.iter().all(|&n| n >= 4),
                "slope {slope} landings {landings:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn slow_walk_clears_the_ground_as_the_swing_foot_passes() -> Result<()> {
        let (world, mut driver) = level_ground()?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut checked = [0; 2];
        for tick in 0..220 {
            let input = MotionInput {
                axes: [0., 0.23],
                ..Default::default()
            };
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, delta, false)?;
            if tick < 40 {
                continue;
            }
            let phase = actor.actor.locomotion().sample().0;
            for (leg, stance) in actor.stance.iter().enumerate() {
                let t = (phase - leg as f64 * 0.5).rem_euclid(1.);
                if (0.73..0.81).contains(&t) {
                    let toe = actor.pose().joint(stance.toe).unwrap();
                    let tip = position.y() + toe[3][1] - toe[1][1] * stance.toe_height
                        + toe[2][1] * 0.112;
                    assert!(tip > 0.01, "leg {leg} phase {t} toe height {tip}");
                    checked[leg] += 1;
                }
            }
        }
        assert!(checked.iter().all(|n| *n > 0));
        Ok(())
    }

    // Measure the evaluated ankle and toe, independently of the probe
    // targets. A lost lock or a lifted pelvis must not hide an intersection.
    fn boot_gaps(actor: &Traveller, world: &PhysicsWorld, position: Vec3) -> Result<[f32; 2]> {
        let frame = Pose3::new(
            position,
            Rotation3::from_axis_angle(Vec3::Y, std::f32::consts::PI - actor.heading())?,
        );
        let mut gaps = [f32::INFINITY; 2];
        for (leg, foot) in actor.feet().feet().enumerate() {
            let stance = &actor.stance[leg];
            let toe = actor.pose().joint(stance.toe).unwrap();
            let point = |i: usize| Vec3::new(toe[i][0], toe[i][1], toe[i][2]);
            let ball = frame.transform_point(point(3) - point(1) * stance.toe_height);
            let tip = ball + frame.transform_vector(point(2)) * 0.105;
            let heel = foot.sole + (foot.sole - ball) * 0.4;
            for p in [heel, foot.sole, ball, tip] {
                let hit = sashiko::animation::FootSupport::cast(world, p, 0.45, 0.8)
                    .ok_or("shoe outside test floor")?;
                gaps[leg] = gaps[leg].min(p.y() - hit.point.y());
            }
        }
        Ok(gaps)
    }

    fn boot_gap(actor: &Traveller, world: &PhysicsWorld, position: Vec3) -> Result<f32> {
        let [left, right] = boot_gaps(actor, world, position)?;
        Ok(left.min(right))
    }

    #[test]
    fn both_legs_clear_the_slope_through_stance_and_swing() -> Result<()> {
        for (slope, lateral) in [(25., false), (-25., false), (18., true), (-18., true)] {
            let (world, mut driver) = ground(f32::to_radians(slope))?;
            let mut actor = Traveller::new(0.);
            let mut position = Vec3::ZERO;
            let mut last = 0.;
            let mut locks = [0; 2];
            let mut free = [0; 2];
            let mut low = f32::INFINITY;
            let mut high = f32::NEG_INFINITY;
            for tick in 0..260 {
                let input = MotionInput {
                    axes: [0., WALK / 3.3],
                    look_at: lateral.then_some(position + Vec3::X * 10.),
                    ..Default::default()
                };
                let step = driver.step(&world, &mut position, input, None, |_| true);
                actor.advance(&world, position, &driver, step, false)?;
                let hip = position.y() + actor.pose().joint(0).unwrap()[3][1];
                if tick > 60 {
                    let gap = boot_gap(&actor, &world, position)?;
                    low = low.min(gap);
                    high = high.max(gap);
                    assert!(
                        (hip - last).abs() < 0.024,
                        "{slope} deg tick {tick} hip {last} -> {hip}"
                    );
                    assert!(actor.feet().body_tilt() < 0.001);
                    for (leg, foot) in actor.feet().feet().enumerate() {
                        if let Some(pin) = foot.target {
                            assert!((pin - foot.sole).length() < 0.001);
                            locks[leg] += 1;
                        } else if foot.weight == 0. {
                            free[leg] += 1;
                        }
                    }
                }
                last = hip;
            }
            println!("{slope} deg min={low} max={high} locked={locks:?}, free={free:?}");
            assert!(low > -0.012 && high < 0.05, "{slope} deg gap {low}..{high}");
            assert!(locks.iter().chain(&free).all(|&n| n > 0));
        }
        Ok(())
    }

    #[test]
    fn stepping_over_a_curb_does_not_drop_the_body_or_retrigger_a_jump() -> Result<()> {
        for (start, height) in [(4., 0.2), (4.4, 0.2), (5., 0.2), (4., 0.3)] {
            let (mut world, mut driver) = level_ground()?;
            world.add_box(
                Pose3::from_translation(Vec3::new(0., height * 0.5 - 0.01, -start - 1.6)),
                Vec3::new(1.4, height * 0.5 + 0.01, 1.6),
                BodyKind::Fixed,
            )?;
            let mut actor = Traveller::new(0.);
            let mut position = Vec3::ZERO;
            let mut soles = [Vec3::ZERO; 2];
            let mut top = 0_f32;
            let mut last = 0.;
            let mut low = f32::INFINITY;
            for tick in 0..460 {
                let input = MotionInput {
                    axes: [0., WALK / 3.3],
                    ..Default::default()
                };
                let step = driver.step(&world, &mut position, input, None, |_| true);
                actor.advance(&world, position, &driver, step, false)?;
                for (previous, foot) in soles.iter_mut().zip(actor.feet().feet()) {
                    if tick > 60 {
                        let delta = (foot.sole - *previous).length();
                        assert!(
                            delta < 0.15,
                            "curb {start} height {height} tick {tick} sole moved {delta}"
                        );
                    }
                    *previous = foot.sole;
                }
                top = top.max(position.y());
                let hip = position.y() + actor.pose().joint(0).unwrap()[3][1];
                if tick > 60 {
                    low = low.min(boot_gap(&actor, &world, position)?);
                    assert_eq!(
                        actor.state(),
                        TravelState::Ground,
                        "curb {start} tick {tick}"
                    );
                    assert!(
                        (hip - last).abs() < 0.05,
                        "curb {start} tick {tick} hip {last} -> {hip}"
                    );
                }
                last = hip;
            }
            assert!(top > height - 0.01 && position.y() < 0.02 && position.z() < -start - 3.2);
            assert!(low > -0.015, "curb {start} gap {low}");
        }
        Ok(())
    }

    #[test]
    fn stopping_near_a_riser_clears_the_lip_and_returns_both_boots_to_rest() -> Result<()> {
        for (brake, height) in [
            (165, 0.2),
            (173, 0.2),
            (181, 0.2),
            (187, 0.2),
            (191, 0.2),
            (193, 0.1),
            (193, 0.2),
            (193, 0.3),
            (201, 0.2),
            (350, 0.2),
            (389, 0.2),
        ] {
            let (mut world, mut driver) = level_ground()?;
            world.add_box(
                Pose3::from_translation(Vec3::new(0., height * 0.5 - 0.01, -5.6)),
                Vec3::new(1.4, height * 0.5 + 0.01, 1.6),
                BodyKind::Fixed,
            )?;
            let mut actor = Traveller::new(0.);
            let mut position = Vec3::ZERO;
            let mut released = position;
            for tick in 0..brake + 75 {
                let input = MotionInput {
                    axes: [0., if tick < brake { WALK / 3.3 } else { 0. }],
                    ..Default::default()
                };
                if tick == brake {
                    released = position;
                }
                let input = actor.balance(&world, position, &driver, input);
                let step = driver.step(&world, &mut position, input, None, |_| true);
                actor.advance(&world, position, &driver, step, false)?;
                if tick < brake {
                    continue;
                }
                assert!((released.z() - position.z()).abs() < 0.36);
                let gaps = boot_gaps(&actor, &world, position)?;
                if tick >= brake + 55 {
                    // A stationary capsule on the rounded corner can have
                    // two locked feet entirely ahead of its centre of mass.
                    let distance = -position.z();
                    let correct_tread = match brake {
                        165 | 173 => distance < 3.79,
                        350 | 389 => distance > 7.38,
                        _ => (4.045..4.25).contains(&distance),
                    };
                    assert!(
                        correct_tread,
                        "brake {brake} height {height} stopped at {distance}"
                    );
                    let pelvis = actor.pose().joint(0).unwrap()[3];
                    let center = distance + pelvis[2];
                    let mut front = f32::NEG_INFINITY;
                    let mut rear = f32::INFINITY;
                    for (foot, stance) in actor.feet().feet().zip(actor.stance) {
                        let toe = actor.pose().joint(stance.toe).unwrap()[3];
                        let ball = distance + toe[2];
                        let heel = -foot.sole.z() + (-foot.sole.z() - ball) * 0.4;
                        // Only credit the part of the sole above this tread.
                        let top = (4.0..7.2).contains(&distance);
                        front = front.max(if top { ball.min(7.2) } else { ball });
                        rear = rear.min(if top { heel.max(4.) } else { heel });
                    }
                    assert!(
                        rear + 0.015 < center && center < front - 0.015,
                        "brake {brake} height {height} support {rear}..{front} center {center}"
                    );
                }
                for (foot, gap) in actor.feet().feet().zip(gaps) {
                    assert!(gap > -0.012, "brake {brake} tick {tick} gap {gap}");
                    if tick >= brake + 55 {
                        assert!(
                            foot.target.is_some() && !foot.limited && gap < 0.012,
                            "brake {brake} tick {tick} gap {gap} {foot:?}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn jump_releases_the_feet_and_recovers_ground_contact_without_a_second_drop() -> Result<()> {
        let (world, mut driver) = level_ground()?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut last = 0.;
        let mut airborne = false;
        let mut landed = false;
        let mut resumed = false;

        for tick in 0..200 {
            let input = MotionInput {
                axes: [0., WALK / 3.3],
                jump: tick == 60,
                ..Default::default()
            };
            let step = driver.step(&world, &mut position, input, None, |_| true);
            let emitted = actor.advance(&world, position, &driver, step, false)?;
            let hip = position.y() + actor.pose().joint(0).unwrap()[3][1];
            match actor.state() {
                TravelState::Takeoff | TravelState::Airborne => {
                    assert!(!emitted && actor.feet().feet().all(|f| f.target.is_none()));
                    airborne |= actor.state() == TravelState::Airborne;
                }
                TravelState::Landing => {
                    assert!(airborne);
                    let gap = boot_gap(&actor, &world, position)?;
                    assert!(gap > -0.01, "landing tick {tick} gap {gap}");
                    assert!(
                        (hip - last).abs() < 0.10,
                        "landing tick {tick} hip {last} -> {hip}"
                    );
                    landed = true;
                }
                TravelState::Ground => resumed |= landed && emitted,
            }
            last = hip;
        }
        assert!(airborne && landed && resumed);
        Ok(())
    }

    #[test]
    fn resonance_marker_follows_the_deferred_reach_once() -> Result<()> {
        let (world, mut driver) = level_ground()?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut peaks = vec![];
        for t in 0..100 {
            let input = MotionInput {
                dodge: t == 2,
                ..Default::default()
            };
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, delta, t == 39)?;
            if actor.resonance == 1. {
                peaks.push(actor.tick());
            }
        }
        assert_eq!(peaks, [2 + 46 + 16]);
        actor.reset(0.);
        assert_eq!(actor.resonance, 0.);
        Ok(())
    }

    #[test]
    fn stance_at_game_speeds_survives_directional_blending() -> Result<()> {
        for (axes, sprint) in [
            ([0., WALK / 3.3], false),
            ([0., 1.], false),
            ([0., 1.], true),
            ([0., -1.], false),
            ([-1., 0.], false),
            ([1., 0.], false),
            ([0.7, 0.7], false),
            ([0., -1.], true),
            ([1., 0.], true),
            ([0.5, 0.], false),
            ([0., 0.2], false),
            ([0., -0.2], false),
            ([0.7, -0.7], false),
            ([0.7, -0.7], true),
            ([0.7, 0.7], true),
            ([0.48, 0.56], true),
        ] {
            let (world, mut driver) = level_ground()?;
            let mut actor = Traveller::new(0.);
            let mut position = Vec3::ZERO;
            let mut first = [None; 2];
            let mut locks = 0usize;
            let mut steps = 0;
            let mut frames = 0;
            let mut limited = 0;
            let mut worst = 0_f32;
            for _ in 0..300 {
                let input = MotionInput {
                    axes,
                    sprint,
                    look_at: Some(position - Vec3::Z),
                    ..Default::default()
                };
                let delta = driver.step(&world, &mut position, input, None, |_| true);
                let emitted = actor.advance(&world, position, &driver, delta, false)?;
                if let Some(step) = actor.footprint {
                    assert!(
                        actor
                            .feet()
                            .feet()
                            .any(|f| f.target.is_some() && step == f.sole)
                    );
                }
                steps += usize::from(emitted);
                for (leg, foot) in actor.feet().feet().enumerate() {
                    if let Some(target) = foot.target {
                        if first[leg].is_none() {
                            locks += 1;
                            first[leg] = Some(target);
                        }
                        worst = worst.max((foot.sole - first[leg].unwrap()).length());
                        limited += usize::from(foot.limited);
                        frames += 1;
                    } else {
                        first[leg] = None;
                    }
                }
            }
            println!(
                "{axes:?} sprint={sprint} steps={steps} locks={locks} frames={frames} limited={limited} slip={worst}"
            );
            assert!(steps > 0 && frames > 0 && locks.abs_diff(steps) <= 1);
            assert_eq!(limited, 0);
            assert!(worst < 0.001);
        }
        Ok(())
    }

    #[test]
    fn level_ground_tracks_the_authored_roll_exactly_once() -> Result<()> {
        let (world, mut driver) = level_ground()?;
        let mut actor = Traveller::new(0.);
        let mut feet = Vec3::ZERO;
        driver.step(&world, &mut feet, MotionInput::default(), None, |_| true);
        let timeline = Traveller::motions().clip("evade")?.timeline();
        assert_eq!(timeline.frames(), 46);
        for i in 1..=46 {
            let resolved = driver.step(
                &world,
                &mut feet,
                MotionInput {
                    axes: [0., 1.],
                    dodge: i == 1,
                    ..Default::default()
                },
                None,
                |_| true,
            );
            assert!(!actor.advance(&world, feet, &driver, resolved, false)?);
            let expected = timeline.phase_motion(0., f64::from(i) / 46.)?.translation[2];
            assert!((f64::from(feet.z()) + expected).abs() < 1e-5);
        }
        Ok(())
    }
}
