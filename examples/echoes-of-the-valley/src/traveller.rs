//! The same settled actor pose is used by replay, direct play and every rendering pass.
use crate::{dir, wrap};
use sashiko::{
    animation::{
        AnimationLibrary, ContactWindow, FootPlacement, FootSupport, JointMask, LegChain,
        LocalBuffer, MotionManifest, MotionSet, PlantSettings, PoseWorkspace,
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

include!(concat!(env!("OUT_DIR"), "/traveller.rs"));
const DODGE: u32 = 1;
const RESONATE: u32 = 2;
const RATE: NonZeroU32 = NonZeroU32::new(60).unwrap();

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// A shorter side step releases its trailing foot sooner. Resolve the
/// authored intervals once per endpoint and blend during diagonal travel.
struct Stance {
    walk: ContactWindow,
    back: ContactWindow,
    left: ContactWindow,
    right: ContactWindow,
    run: ContactWindow,
}

impl Stance {
    fn load(set: &MotionSet, tip: usize) -> Result<Self> {
        let contact = |name| -> Result<ContactWindow> {
            set.clip(name)?
                .timeline()
                .contact(tip)
                .ok_or_else(|| format!("missing foot contact for {name}").into())
        };
        Ok(Self {
            walk: contact("walk")?,
            back: contact("back")?,
            left: contact("left")?,
            right: contact("right")?,
            run: contact("run")?,
        })
    }

    fn blended(&self, [x, z]: [f32; 2], lateral: f32, run: f32) -> ContactWindow {
        let forward = if z < 0. { self.back } else { self.walk };
        let side = if x < 0. { self.right } else { self.left };
        forward.lerp(side, lateral).lerp(self.run, run)
    }
}

struct Assets {
    motion: MotionSet,
    gaits: Arc<Gaits>,
    field: Arc<DirectionalSet>,
    layers: Arc<ActionSet>,
    legs: [LegChain; 2],
    stance: [Stance; 2],
    roll: Arc<[RollStep]>,
}

fn assets() -> &'static Assets {
    static SET: OnceLock<Assets> = OnceLock::new();
    SET.get_or_init(|| Assets::load().expect("validated traveller clips"))
}

impl Assets {
    fn load() -> Result<Self> {
        let motion = AnimationLibrary::new(50000).prepare(
            &MotionManifest::parse(include_bytes!(concat!(env!("OUT_DIR"), "/traveller.json")))?,
            &[],
            embedded,
        )?;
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
        let walk = motion.clip("walk")?;
        let run = motion.clip("run")?;
        let gaits = Gaits::from_clips(
            walk.clone(),
            Some(run.clone()),
            settings.walk,
            settings.run,
            RATE,
        )?;
        let w = settings.walk;
        let field = DirectionalSet::new(
            walk.timeline(),
            vec![
                ([0., 0.], motion.clip("idle")?.clone()),
                ([0., w], walk.clone()),
                ([w, 0.], motion.clip("left")?.clone()),
                ([0., -w], motion.clip("back")?.clone()),
                ([-w, 0.], motion.clip("right")?.clone()),
                ([0., settings.run], run.clone()),
            ],
            vec![
                [0, 1, 2],
                [0, 2, 3],
                [0, 3, 4],
                [0, 4, 1],
                [1, 5, 2],
                [1, 4, 5],
            ],
            Some(AirClips {
                takeoff: motion.clip("takeoff")?.clone(),
                airborne: motion.clip("air")?.clone(),
                landing: motion.clip("land")?.clone(),
            }),
        )?;
        let roll = motion.clip("roll")?;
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
                fade_ticks: 3,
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
        assert_eq!(timeline.sample_rate(), RATE);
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
        let [left, right] = legs.map(|leg| Stance::load(&motion, leg.tip));
        Ok(Self {
            motion,
            gaits,
            field,
            layers,
            legs,
            stance: [left?, right?],
            roll,
        })
    }
}

pub struct Traveller {
    actor: Character,
    base: DirectionalPose,
    local: LocalBuffer,
    pose: PoseWorkspace,
    feet: FootPlacement<ColliderId>,
    stance: &'static [Stance; 2],
    heading: f32,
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
            actor: Character::new(
                Locomotion::new(a.gaits.clone())
                    .with_stride([0.76, 1.7, 2.65])
                    .unwrap(),
                a.layers.clone(),
            ),
            base: DirectionalPose::new(a.field.clone(), RATE, 5),
            local: LocalBuffer::new(skeleton),
            pose,
            stance: &a.stance,
            feet: FootPlacement::new(
                rig,
                PlantSettings {
                    pelvis: a.motion.chain("body").unwrap()[0],
                    max_shift: 0.14,
                    max_tilt: 0.07,
                    max_lock_distance: 0.43,
                    release_ticks: 4,
                },
                &a.legs,
            )
            .unwrap(),
            heading,
            queued: false,
            settled: false,
            unsupported: 0,
        }
    }
    pub fn reset(&mut self, heading: f32) {
        self.actor.reset();
        self.base.reset();
        self.feet.reset();
        self.heading = heading;
        self.queued = false;
        self.settled = false;
        self.unsupported = 0;
    }

    /// Return a step event once, at the marker crossed by this fixed tick.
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
        let in_flight = self.settled && !grounded && (rising || self.unsupported > 2);
        let rolling = motion.rolling() > 0;
        let turn = wrap(motion.movement_facing() - self.heading);
        self.heading = if rolling {
            motion.movement_facing()
        } else {
            wrap(self.heading + turn.clamp(-0.42, 0.42))
        };
        let forward = dir(self.heading);
        let planar = Vec3::new(resolved.travel.x(), 0., resolved.travel.z()) * RATE.get() as f32;
        let speed = if grounded && !rolling && planar.length() > 0.1 {
            planar.length()
        } else {
            0.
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
        let result = self
            .actor
            .advance(self.actor.tick() + 1, speed, requests, &mut events)?;
        let step = events[..result.notifications]
            .iter()
            .any(|e| matches!(e, Notification::MovementMarker(_)));
        let (phase, _, run) = self.actor.locomotion().sample();
        let base = self.base.advance(velocity, !in_flight, rising, phase)?;
        self.local.mix(&[(base.sample(), 1.)])?;
        self.actor.apply_layers(&mut self.local)?;
        self.local.sample().evaluate(&mut self.pose)?;
        let facing = Rotation3::from_axis_angle(Vec3::Y, std::f32::consts::PI - self.heading)?;
        let frame = Pose3::new(position, facing);
        let walking = self.base.state() == TravelState::Ground;
        let lateral = (velocity[0].abs() / speed.max(0.1)).min(1.);
        self.feet.advance(&mut self.pose, frame, |leg, p| {
            let planted = speed == 0.
                || self.stance[leg]
                    .blended(velocity, lateral, run)
                    .contains(phase);
            if grounded && !rolling && (planted || !walking) {
                FootSupport::cast(world, p, 0.36, 0.4)
            } else {
                None
            }
        })?;
        Ok(step)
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

    fn level_ground() -> Result<(PhysicsWorld, ThirdPerson)> {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        world.add_box(
            Pose3::from_translation(-Vec3::Y),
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
    fn stance_at_game_speeds_survives_directional_blending() -> Result<()> {
        for (axes, sprint) in [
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
                steps += usize::from(actor.advance(&world, position, &driver, delta, false)?);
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
        let timeline = Traveller::motions().clip("roll")?.timeline();
        assert_eq!(timeline.frames(), 24);
        for i in 1..=24 {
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
            let expected = timeline.phase_motion(0., f64::from(i) / 24.)?.translation[2];
            assert!((f64::from(feet.z()) + expected).abs() < 1e-5);
        }
        Ok(())
    }
}
