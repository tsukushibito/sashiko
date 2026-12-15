//! Bind motion names, rig, gait and action policy once at load time.
use super::{DODGE, EASY_RUN, RATE, RESONATE, Result, Stance, WALK, embedded, turn::Steering};
use sashiko::{
    animation::{
        AnimationLibrary, FootPlacement, JointMask, LegChain, MotionManifest, MotionSet,
        PlantSettings,
        character::{
            Action, ActionClip, ActionSet, AirClips, DirectionalSet, Gaits, Interrupt, Locomotion,
            Slot,
        },
    },
    math::Vec3,
    physics::ColliderId,
    space::{MotionSettings, RollStep},
};
use std::sync::{Arc, OnceLock};

pub(super) struct Assets {
    pub(super) motion: MotionSet,
    pub(super) steering: Steering,
    pub(super) mass: sashiko::animation::balance::MassDistribution,
    pub(super) gait: Locomotion,
    pub(super) field: Arc<DirectionalSet>,
    pub(super) layers: Arc<ActionSet>,
    pub(super) legs: [LegChain; 2],
    pub(super) stance: [Stance; 2],
    pub(super) roll: Arc<[RollStep]>,
}

static SET: OnceLock<Assets> = OnceLock::new();
// 1,827 frames on the 67-joint local rig. Bound decoded samples at import.
pub(super) const SAMPLE_LIMIT: usize = 140_000;

pub(super) fn assets() -> &'static Assets {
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
    fn reference() -> Result<MotionManifest> {
        MotionManifest::parse(include_bytes!(concat!(env!("OUT_DIR"), "/traveller.json")))
    }

    fn simulation() -> Result<MotionSet> {
        AnimationLibrary::new(SAMPLE_LIMIT).prepare(&Self::reference()?, &[], embedded)
    }

    #[cfg(any(test, all(windows, feature = "desktop")))]
    pub(super) fn playable(folder: &std::path::Path) -> Result<Self> {
        let reference = Self::reference()?;
        let names = reference.names().collect::<Vec<_>>();
        let motion =
            AnimationLibrary::new(SAMPLE_LIMIT).open(&folder.join("traveller.json"), &names)?;
        if motion.rig().joint("mixamorig:Hips") != Some(0) {
            return Err("expected a locally prepared Mixamo traveller".into());
        }
        // Validate the gameplay clock once, before publishing the set. Retargeting
        // can change limb lengths and root travel, never dodge distance or events.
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
        Self::load(motion)
    }

    fn load(motion: MotionSet) -> Result<Self> {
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
            LegChain::from_chain(rig, motion.chain("leg_l")?, Vec3::Z)?,
            LegChain::from_chain(rig, motion.chain("leg_r")?, Vec3::Z)?,
        ];
        if motion.chain("body")?.first() != Some(&0) || legs[0].tip == legs[1].tip {
            return Err("invalid pelvis or foot bindings".into());
        }
        let left = Stance::load(&motion, legs[0].tip, "toe_l")?;
        let right = Stance::load(&motion, legs[1].tip, "toe_r")?;
        let gait = Locomotion::new(gaits).with_stride(&[
            (0., 0.32),
            (WALK, 1.40),
            (EASY_RUN, 1.65),
            (settings.walk, 2.38),
            (settings.run, 4.0),
        ])?;
        let prepared = Self {
            steering: Steering::load(&motion, &gait)?,
            mass: super::balance::distribution(&motion)?,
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
            self.motion.rig(),
            PlantSettings {
                pelvis: 0,
                // One 20 cm riser plus flexion for the lower knee.
                max_shift: 0.235,
                // Keep the authored spine angle when the support foot changes.
                max_tilt: 0.,
                max_lock_distance: 0.43,
                max_lock_angle: 0.55,
                release_ticks: 4,
            },
            &self.legs,
        )?)
    }
}

impl super::Traveller {
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn prepare(root: &std::path::Path) -> Result<()> {
        let folder = root.join("traveller");
        let assets = Assets::playable(&folder).map_err(|error| {
            format!("Erika Archer is required. Run prepare_traveller.py --mixamo-fbx <FBX> --assets \"{}\".\n{error}", root.display())
        })?;
        SET.set(assets)
            .map_err(|_| "traveller already initialized".into())
    }
}
