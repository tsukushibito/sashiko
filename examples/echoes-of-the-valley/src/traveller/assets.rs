//! Bind motion names, rig, gait and action policy once at load time.
use super::{DODGE, EASY_RUN, RATE, RESONATE, Result, Stance, WALK, embedded, turn::Steering};
use sashiko::{
    animation::{
        AnimationLibrary, JointMask, MotionManifest, MotionSet, PoseWorkspace,
        character::{
            Action, ActionClip, ActionSet, AirClips, DirectionalSet, FootPlacement, Gaits,
            Interrupt, LegChain, Locomotion, PlantSettings, Slot,
        },
    },
    math::Vec3,
    physics::ColliderId,
    space::{MotionSettings, RollStep},
};
use std::sync::{Arc, OnceLock};

pub(super) struct Assets {
    #[cfg(any(test, all(windows, feature = "desktop")))]
    local: Option<std::path::PathBuf>,
    pub(super) motion: MotionSet,
    pub(super) steering: Steering,
    pub(super) mass: sashiko::animation::character::balance::MassDistribution,
    pub(super) rest: super::balance::RestPose,
    pub(super) gait: Locomotion,
    pub(super) field: Arc<DirectionalSet>,
    pub(super) layers: Arc<ActionSet>,
    pub(super) legs: [LegChain; 2],
    pub(super) stance: [Stance; 2],
    pub(super) roll: Arc<[RollStep]>,
}

static SET: OnceLock<Assets> = OnceLock::new();
// Up to 1,737 samples per joint on the 64-joint and 67-joint rigs.
pub(super) const SAMPLE_LIMIT: usize = 140_000;

pub(super) fn assets() -> &'static Assets {
    SET.get_or_init(|| {
        // Opt into the same local model in isolated test and profiling processes.
        #[cfg(test)]
        if let Some(folder) = std::env::var_os("SASHIKO_TEST_TRAVELLER") {
            return Assets::local(std::path::Path::new(&folder)).expect("prepared Mixamo model");
        }
        Assets::bundled()
            .and_then(|motion| Assets::load(motion, super::feet::Shoe::MANNEQUIN))
            .expect("validated UAL2 mannequin clips")
    })
}

impl Assets {
    fn reference() -> Result<MotionManifest> {
        MotionManifest::parse(include_bytes!(concat!(env!("OUT_DIR"), "/traveller.json")))
    }

    pub(super) fn bundled() -> Result<MotionSet> {
        AnimationLibrary::new(SAMPLE_LIMIT).prepare(&Self::reference()?, &[], embedded)
    }

    #[cfg(any(test, all(windows, feature = "desktop")))]
    pub(super) fn local(folder: &std::path::Path) -> Result<Self> {
        let reference = Self::reference()?;
        let names = reference.names().collect::<Vec<_>>();
        let motion =
            AnimationLibrary::new(SAMPLE_LIMIT).open(&folder.join("traveller.json"), &names)?;
        if motion.rig().joint("mixamorig:Hips") != Some(0) {
            return Err("expected a locally prepared Mixamo traveller".into());
        }
        // Keep timing, dodge displacement and action markers identical across models.
        for name in names {
            let expected = reference.timeline(name, embedded)?;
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
        let mut assets = Self::load(motion, super::feet::Shoe::ARCHER)?;
        assets.local = Some(folder.to_owned());
        Ok(assets)
    }

    fn load(motion: MotionSet, shoe: super::feet::Shoe) -> Result<Self> {
        let settings = MotionSettings::default();
        let rig = motion.rig();
        let skeleton = rig.skeleton();
        let spine = motion.endpoint("upper")?;
        let upper = JointMask::subtree(skeleton, spine, 0.5)?;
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
                    mask: JointMask::full(skeleton),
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
                    mask: upper,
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
            LegChain::from_chain(rig.bind_pose(), motion.chain("leg_l")?, Vec3::Z)?,
            LegChain::from_chain(rig.bind_pose(), motion.chain("leg_r")?, Vec3::Z)?,
        ];
        if motion.chain("body")?.first() != Some(&0) || legs[0].tip == legs[1].tip {
            return Err("invalid pelvis or foot bindings".into());
        }
        let left = Stance::load(&motion, legs[0].tip, "toe_l", shoe)?;
        let right = Stance::load(&motion, legs[1].tip, "toe_r", shoe)?;
        let gait = Locomotion::new(gaits).with_stride(&[
            (0., 0.32),
            (WALK, 1.40),
            (EASY_RUN, 1.65),
            (settings.walk, 2.38),
            (settings.run, 4.0),
        ])?;
        let mass = super::balance::distribution(&motion)?;
        let mut idle = PoseWorkspace::all(skeleton);
        motion
            .clip("idle")?
            .sample_at(0, RATE)
            .evaluate(&mut idle)?;
        let rest = super::balance::RestPose::sample(&idle, &legs, &mass)?;
        let prepared = Self {
            #[cfg(any(test, all(windows, feature = "desktop")))]
            local: None,
            steering: Steering::load(&motion, &gait)?,
            mass,
            rest,
            motion,
            gait,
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

    pub(super) fn feet(&self) -> Result<FootPlacement<ColliderId>> {
        Ok(FootPlacement::new(
            self.motion.rig().bind_pose(),
            PlantSettings {
                pelvis: 0,
                // One 20 cm riser plus flexion for the lower knee.
                max_shift: 0.235,
                // Keep the authored spine angle when the support foot changes.
                max_tilt: 0.,
                max_lock_distance: 0.43,
                // Pivot about the support before the long forefoot sweeps
                // sideways during the hand-off to the next step.
                max_lock_angle: 0.20,
                release_ticks: 4,
            },
            &self.legs,
        )?)
    }
}

impl super::Traveller {
    #[cfg(any(test, all(windows, feature = "desktop")))]
    pub(crate) fn mesh() -> Result<sashiko::animation::MeshBinding> {
        let set = assets();
        if let Some(folder) = &set.local {
            set.motion.load_mesh(|key| std::fs::read(folder.join(key)))
        } else {
            set.motion.load_mesh(embedded)
        }
    }

    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn local_folder() -> Option<&'static std::path::Path> {
        assets().local.as_deref()
    }

    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn prepare_local(root: &std::path::Path) -> Result<()> {
        let folder = root.join("traveller");
        let assets = Assets::local(&folder).map_err(|error| {
            format!(
                "Cannot load --local-traveller at {}.\n{error}",
                folder.display()
            )
        })?;
        SET.set(assets)
            .map_err(|_| "traveller already initialized".into())
    }
}
