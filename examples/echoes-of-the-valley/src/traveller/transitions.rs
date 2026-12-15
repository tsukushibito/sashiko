//! Entry frames are indexed once. At a change of intent, compare the previous
//! settled pose and the controller forecast against the recorded trajectories.
use super::{MotionSet, RATE, Result, WALK, dir, local_vector};
use sashiko::animation::character::Locomotion;
use sashiko::{
    animation::{
        ContactWindow, PoseClip, PoseWorkspace,
        matching::{Landmarks, MotionIndex, MotionPose, PathPoint, Query, Weights},
    },
    space::{MotionSettings, ThirdPerson},
};

const HORIZONS: [u16; 3] = [6, 12, 21];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Start,
    Stop,
    Turn,
}

pub(super) struct Take {
    pub kind: Kind,
    pub leg: usize,
    pub speed: f32,
    pub contacts: [ContactWindow; 2],
    pub yaw: f32,
    pub phase_step: f64,
}

impl Take {
    pub(super) fn running(&self) -> bool {
        self.speed >= super::EASY_RUN
    }
}

pub(super) struct Catalogue(MotionIndex<Take>);

pub(super) struct Request {
    pub kind: Kind,
    pub speed: f32,
    pub heading: f32,
    pub angle: f32,
    pub support: Option<usize>,
    pub pose: MotionPose,
}

#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub take: &'static Take,
    pub clip: &'static PoseClip,
    pub frame: usize,
}

impl Catalogue {
    pub(super) fn load(motion: &MotionSet, gait: &Locomotion) -> Result<Self> {
        let feet = [motion.endpoint("leg_l")?, motion.endpoint("leg_r")?];
        let joints = [motion.chain("body")?[0], feet[0], feet[1]];
        let times = HORIZONS.map(|t| f32::from(t) / RATE.get() as f32);
        let mut index = MotionIndex::new(motion.rig().skeleton(), joints, times)?;
        let limits = MotionSettings::default();
        let speeds = [("walk", WALK), ("jog", limits.walk), ("sprint", limits.run)];
        let moves = [
            ("start", Kind::Start),
            ("stop", Kind::Stop),
            ("step", Kind::Turn),
            ("spin", Kind::Turn),
            ("reverse_step", Kind::Turn),
            ("reverse_spin", Kind::Turn),
        ];
        for (name, speed) in speeds {
            // Use the same calibrated distance curve as the live stride.
            let mut clock = gait.restarted();
            clock.advance(speed)?;
            let phase_step = clock.sample().0;
            for (prefix, kind) in moves {
                for (leg, suffix) in ["l", "r"].into_iter().enumerate() {
                    let name = format!("{prefix}_{name}_{suffix}");
                    let clip = motion.clip(&name)?;
                    let time = clip.timeline();
                    let yaw = time.phase_motion(0., 1.)?.yaw as f32;
                    // +Z clip yaw grows to the left. A step turns away from the
                    // support leg, a spin turns toward it.
                    let positive = prefix.ends_with("spin") == (leg == 0);
                    if time.is_looping()
                        || time.sample_rate() != RATE
                        || !(10..=255).contains(&time.frames())
                        || (kind == Kind::Turn && (yaw.abs() < 1. || (yaw > 0.) != positive))
                    {
                        return Err(format!("invalid transition {name}").into());
                    }
                    let [Some(l), Some(r)] = feet.map(|joint| time.contact(joint)) else {
                        return Err(format!("missing transition stance {name}").into());
                    };
                    let tag = Take {
                        kind,
                        speed,
                        leg,
                        contacts: [l, r],
                        yaw,
                        phase_step,
                    };
                    // Enter up to 83 ms into the anticipation. Never skip the
                    // actual change of support just to match a similar pose.
                    index.insert(tag, clip.clone(), 0..6)?;
                }
            }
        }
        Ok(Self(index))
    }

    pub(super) fn sample(&self, pose: &PoseWorkspace) -> Landmarks {
        self.0
            .sample(pose)
            .expect("complete traveller pose on its prepared rig")
    }

    pub(super) fn select(&'static self, motion: &ThirdPerson, request: Request) -> Selection {
        let Request {
            kind,
            speed,
            heading,
            angle,
            support,
            pose,
        } = request;
        let path = motion.predict(HORIZONS);
        let duration = f32::from(super::turn::turn_ticks(angle));
        let query = Query {
            pose,
            path: std::array::from_fn(|i| {
                let u = (f32::from(HORIZONS[i]) / duration).min(1.);
                PathPoint {
                    displacement: local_vector(path[i], heading),
                    facing: local_vector(dir(heading + angle * u), heading),
                }
            }),
            weights: Weights {
                position: 5.,
                velocity: 0.008,
                displacement: 0.65,
                facing: 0.85,
            },
        };
        let m = self
            .0
            .search(&query, |tag| {
                if tag.kind != kind
                    || support.is_some_and(|leg| tag.leg != leg)
                    || (kind == Kind::Turn && angle * tag.yaw > 0.)
                {
                    return None;
                }
                // The data's original stride length can be much shorter than a
                // full stick deflection. Keep nominal gameplay speed as a feature.
                Some(0.65 * (tag.speed - speed).powi(2))
            })
            .expect("both supports and turn signs are populated");
        Selection {
            take: m.tag,
            clip: m.clip,
            frame: m.frame,
        }
    }
}
