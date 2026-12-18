use super::{RATE, Result, trial::Trial};
use sashiko::{
    animation::{
        AnimationLibrary, ContactWindow, LocalBuffer, MotionSet, PoseClip, PoseWorkspace,
        RootMotion,
        character::{FootPlacement, FootTarget, LegChain, PlantSettings},
        footing,
    },
    math::{Pose3, Vec3},
    physics::{Bodies, BodyKind, CapsuleMotor, ColliderId, PhysicsWorld},
};
use std::path::Path;

const HUMAN: [&str; 3] = ["idle", "walk", "run"];
const QUAD: [&str; 3] = ["survey", "prowl", "bound"];
const ACTION: [&str; 3] = ["approach", "lunge", "turn"];
pub const MODELS: [&str; 4] = ["primary", "traveller", "fox", "shepherd"];
pub const WALL_CENTER: Vec3 = Vec3::new(0., 0.65, 0.90);
pub const WALL_HALF: Vec3 = Vec3::new(1., 0.65, 0.08);
pub const RADIUS: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Human,
    Quadruped,
    Target,
}

pub struct Bank {
    pub sets: [MotionSet; 4],
    pub path_capacity: usize,
    floor: PhysicsWorld,
    blocked: PhysicsWorld,
    motor: CapsuleMotor,
    start: RootMotion,
}

impl Bank {
    pub fn load(folder: &Path) -> Result<Self> {
        let mut library = AnimationLibrary::new(100_000);
        let mut load = |i: usize, names: &[&str]| {
            library.open(&folder.join(format!("{}.json", MODELS[i])), names)
        };
        let sets = [
            load(0, &HUMAN)?,
            load(1, &["idle", "walk", "run", "resonate", "turn"])?,
            load(2, &QUAD)?,
            load(3, &QUAD)?,
        ];
        let mut path_capacity = 0;
        for name in super::trial::MOVES {
            path_capacity = path_capacity.max(sets[1].clip(name)?.timeline().frames() + 1);
        }
        for set in &sets {
            for name in set.names() {
                if set.clip(name)?.timeline().sample_rate() != RATE {
                    return Err("lab takes must match the fixed clock".into());
                }
            }
        }
        for (pair, names) in [(&sets[..2], HUMAN), (&sets[2..], QUAD)] {
            for name in names {
                if pair[0].clip(name)?.timeline().frames()
                    != pair[1].clip(name)?.timeline().frames()
                {
                    return Err("matched takes must have equal duration".into());
                }
            }
        }
        let ground = || -> Result<PhysicsWorld> {
            let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
            world.add_box(
                Pose3::from_translation(-Vec3::Y),
                Vec3::new(12., 1., 12.),
                BodyKind::Fixed,
            )?;
            Ok(world)
        };
        let mut blocked = ground()?;
        blocked.add_box(
            Pose3::from_translation(WALL_CENTER),
            WALL_HALF,
            BodyKind::Fixed,
        )?;
        // Resolve the capsule's clearance once on the common start surface.
        // Both authored and corrected paths start at the same supported pose.
        let floor = ground()?;
        // The recorded running arm swing reaches 0.40 m ahead of the
        // actor. Reserve clearance for the fingers during the stop blend.
        let motor = CapsuleMotor::new(RADIUS, 1.78, 0.2, 0.85, 0.2)?;
        let settled = motor.resolve(&floor, Vec3::ZERO, Vec3::ZERO, Bodies::Fixed);
        if settled.ground.is_none() {
            return Err("missing start surface".into());
        }
        Ok(Self {
            sets,
            path_capacity,
            floor,
            blocked,
            motor,
            start: RootMotion {
                translation: settled.translation.to_array().map(f64::from),
                yaw: 0.,
            },
        })
    }
}

pub struct Actor<'a> {
    pub set: &'a MotionSet,
    clip: &'a PoseClip,
    contacts: Vec<(usize, ContactWindow)>,
    pub stride: Vec3,
    pub pose: PoseWorkspace,
    pub feet: FootPlacement<ColliderId>,
    pub root: Pose3,
}

impl<'a> Actor<'a> {
    fn new(set: &'a MotionSet, quad: bool) -> Result<Self> {
        let roles: &[&str] = if quad {
            &["front_l", "front_r", "hind_l", "hind_r"]
        } else {
            &["leg_l", "leg_r"]
        };
        let rig = set.rig();
        let legs = roles
            .iter()
            .map(|&key| {
                let bend = if key.starts_with("front") {
                    -Vec3::Z
                } else {
                    Vec3::Z
                };
                Ok(LegChain::from_chain(
                    rig.bind_pose(),
                    set.chain(key)?,
                    bend,
                )?)
            })
            .collect::<Result<Vec<_>>>()?;
        let clip = set.clip(if quad { QUAD[0] } else { HUMAN[0] })?;
        let contacts = legs
            .iter()
            .map(|leg| {
                let window = clip
                    .timeline()
                    .contact(leg.tip)
                    .ok_or("missing rest contact")?;
                Ok((leg.tip, window))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            set,
            clip,
            contacts,
            stride: Vec3::ZERO,
            pose: PoseWorkspace::all(rig.skeleton()),
            root: Pose3::IDENTITY,
            feet: FootPlacement::new(
                rig.bind_pose(),
                PlantSettings {
                    pelvis: set.chain("body")?[0],
                    max_shift: 0.16,
                    max_tilt: 0.22,
                    max_lock_distance: 0.46,
                    max_lock_angle: std::f32::consts::PI,
                    release_ticks: 4,
                },
                &legs,
            )?,
        })
    }

    pub fn joint(&self, joint: usize) -> Vec3 {
        let [x, y, z, _] = self.pose.joint(joint).unwrap()[3];
        Vec3::new(x, y, z)
    }

    pub fn stance(&self, leg: usize) -> ContactWindow {
        self.contacts[leg].1
    }

    pub fn select(&mut self, name: &str) -> Result<()> {
        self.clip = self.set.clip(name)?;
        for (tip, window) in &mut self.contacts {
            *window = self
                .clip
                .timeline()
                .contact(*tip)
                .ok_or("missing contact for this leg")?;
        }
        // The measured strides were centered on linear paths by the cooker.
        // Fox actions are in-place, so scale a nominal stride by rest-leg length.
        self.stride = match name {
            "prowl" | "bound" => {
                let hip = self.set.chain("hind_l")?[0];
                let h = self.set.rig().bind_pose().joint(hip).unwrap()[3][1];
                let stride = if name == "prowl" { 1.6 } else { 4.4 };
                Vec3::Z * (h * stride)
            }
            _ => self
                .clip
                .timeline()
                .phase_motion(0., 1.)?
                .translation
                .map(|v| v as f32)
                .into(),
        };
        Ok(())
    }

    fn sample(&mut self, world: &PhysicsWorld, tick: u64, plant: bool) -> Result<()> {
        let phase = tick as f64 / self.clip.timeline().frames() as f64;
        self.clip.sample_at(tick, RATE).evaluate(&mut self.pose)?;
        self.root = Pose3::from_translation(self.stride * phase as f32);
        self.feet.advance(&mut self.pose, self.root, |leg, sole| {
            let window = self.contacts[leg].1;
            if !plant || !window.contains(phase) {
                return None;
            }
            let mut support = footing::probe(world, sole, 0.4, 0.4)?;
            // Rebase a contact spanning the seam by the same stride as the
            // visible root. Both positions stay bounded over long previews.
            if phase < window.start {
                support.pose.translation = support.pose.translation - self.stride;
            }
            Some(FootTarget::Plant(support))
        })?;
        Ok(())
    }
}

pub struct Lab<'a> {
    bank: &'a Bank,
    pub actors: [Actor<'a>; 4],
    pub trial: Option<Trial<'a>>,
    pub mode: Mode,
    pub index: usize,
    pub tick: u64,
    pub wall: bool,
    pub plant: bool,
    pub paths: Vec<[Vec3; 2]>,
    blend: LocalBuffer,
}

impl<'a> Lab<'a> {
    pub fn new(bank: &'a Bank) -> Result<Self> {
        let [a, b, c, d] = &bank.sets;
        let mut lab = Self {
            bank,
            actors: [
                Actor::new(a, false)?,
                Actor::new(b, false)?,
                Actor::new(c, true)?,
                Actor::new(d, true)?,
            ],
            trial: None,
            mode: Mode::Quadruped,
            index: 1,
            tick: 0,
            wall: false,
            plant: true,
            paths: Vec::with_capacity(bank.path_capacity),
            blend: LocalBuffer::new(b.rig().skeleton()),
        };
        lab.select(Mode::Quadruped, 1, false)?;
        Ok(lab)
    }

    pub fn pair(&self) -> &[Actor<'a>; 2] {
        let start = if self.mode == Mode::Quadruped { 2 } else { 0 };
        self.actors[start..start + 2].try_into().unwrap()
    }

    pub fn clip_name(&self) -> &'static str {
        match self.mode {
            Mode::Human => HUMAN[self.index],
            Mode::Quadruped => QUAD[self.index],
            Mode::Target => ACTION[self.index],
        }
    }

    pub fn duration(&self) -> u64 {
        if let Some(t) = &self.trial {
            return t.end + 48;
        }
        self.pair()[0].clip.timeline().frames() as u64
    }

    pub fn select(&mut self, mode: Mode, index: usize, wall: bool) -> Result<()> {
        if index >= 3 {
            return Err("choose 1, 2 or 3".into());
        }
        self.mode = mode;
        self.index = index;
        self.tick = 0;
        self.paths.clear();
        self.wall = mode == Mode::Target && index < 2 && wall;
        for actor in &mut self.actors {
            actor.feet.reset();
            actor.root = Pose3::IDENTITY;
        }
        self.trial = if mode == Mode::Target {
            Some(Trial::new(&mut self.actors[1], index, self.bank.start)?)
        } else {
            let name = self.clip_name();
            let start = if mode == Mode::Quadruped { 2 } else { 0 };
            for actor in &mut self.actors[start..start + 2] {
                actor.select(name)?;
            }
            None
        };
        self.evaluate()
    }

    pub fn step(&mut self) -> Result<()> {
        self.tick += 1;
        if self.tick >= self.duration() {
            if self.trial.is_some() {
                return self.select(self.mode, self.index, self.wall);
            }
            self.tick = 0;
        }
        self.evaluate()
    }

    fn evaluate(&mut self) -> Result<()> {
        if let Some(trial) = &mut self.trial {
            let world = if self.wall {
                &self.bank.blocked
            } else {
                &self.bank.floor
            };
            trial.step(
                self.tick,
                &self.bank.motor,
                world,
                &mut self.actors[1],
                &mut self.blend,
            )?;
            if self.tick <= trial.end {
                self.paths.push(
                    [trial.nominal, trial.actual]
                        .map(|r| Vec3::from_array(r.translation.map(|v| v as f32))),
                );
            }
        } else {
            let start = if self.mode == Mode::Quadruped { 2 } else { 0 };
            for actor in &mut self.actors[start..start + 2] {
                actor.sample(&self.bank.floor, self.tick, self.plant)?;
            }
        }
        Ok(())
    }
}
