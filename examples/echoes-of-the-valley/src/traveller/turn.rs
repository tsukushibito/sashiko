//! Steer the visible body and play one matched transition at a time. The
//! capsule keeps its own direction, acceleration, collision and roll travel.
mod playback;
use super::{
    MotionSet, RATE, Result, Travel, assets, dir, smooth,
    transitions::{Catalogue, Kind, Request, Selection},
    wrap,
};
use playback::{CUT_IN, Play};
use sashiko::{
    animation::{LocalBuffer, PoseWorkspace, footing::Footbase, matching::Landmarks},
    math::Vec3,
    space::ThirdPerson,
};
use std::f32::consts::PI;

pub(super) struct Steering {
    catalogue: Catalogue,
    spine: usize,
    chest: usize,
    neck: usize,
}

impl Steering {
    pub(super) fn load(
        motion: &MotionSet,
        gait: &sashiko::animation::character::Locomotion,
    ) -> Result<Self> {
        Ok(Self {
            catalogue: Catalogue::load(motion, gait)?,
            spine: motion.endpoint("upper")?,
            chest: motion.endpoint("chest")?,
            neck: motion.endpoint("neck")?,
        })
    }
}

enum Change {
    Begin(Kind),
    Release,
    Continue,
}

// Near a half turn either direction reaches the same target. Pivot toward
// a trailing plant and away from a leading one, including the distance
// still travelled while braking.
fn pivot(error: f32, heading: f32, leg: usize, pose: Landmarks, motion: &ThirdPerson) -> f32 {
    if error.abs() <= PI - 0.06 {
        return error;
    }
    let [coast] = motion.predict([6]);
    let plant = pose.0[1 + leg] - pose.0[0];
    let trailing = plant.z() - coast.dot(dir(heading)) < -0.12;
    let right = (leg == 0) != trailing;
    if (error > 0.) != right {
        error - error.signum() * 2. * PI
    } else {
        error
    }
}

// Path queries and playback must use the same heading horizon.
pub(super) fn turn_ticks(angle: f32) -> u8 {
    ((angle.abs() / PI * 22.).ceil() as u8).max(16)
}

#[derive(Default)]
pub(super) struct Turn {
    play: Option<Play>,
    previous: Option<Landmarks>,
    outgoing: Option<(Play, u8)>,
    lead: f32,
    lean: f32,
    pitch: f32,
    speed: f32,
    intent: Vec3,
    pub(super) residual: Vec3,
}

impl Turn {
    pub(super) fn transfer(&self) -> Option<(Kind, f32)> {
        self.play.map(|p| {
            let take = p.selection.take;
            (take.kind, take.speed)
        })
    }

    pub(super) fn active(&self) -> bool {
        self.play
            .is_some_and(|p| p.selection.take.kind == Kind::Turn)
    }

    pub(super) fn alignment(&self) -> Option<(f64, usize)> {
        self.play.as_ref()?.alignment()
    }

    /// The last loop's marker can otherwise sound a second time when the
    /// transition pins the very foot that just carried the body into it.
    pub(super) fn leaving_stride(&self) -> bool {
        self.play
            .is_some_and(|p| p.selection.take.kind == Kind::Turn && p.tick < CUT_IN)
    }

    // Long turns can be interrupted by another intent. A locked sidestep
    // or retreat keeps the directional pose instead of starting straight.
    fn change(&self, heading: f32, facing: f32, prior: Vec3) -> Change {
        let turning = self.play.is_some_and(|p| {
            p.selection.take.kind == Kind::Turn && wrap(facing - p.heading - p.angle).abs() <= 0.4
        });
        let moving = self.intent.dot(self.intent) > 0.01;
        let was_moving = prior.dot(prior) > 0.01;
        let straight = |v: Vec3| v.normalize_or_zero().dot(dir(heading)) > 0.88;
        if wrap(facing - heading).abs() > 0.82 && !turning {
            Change::Begin(Kind::Turn)
        } else if was_moving && !moving && straight(prior) {
            Change::Begin(Kind::Stop)
        } else if !was_moving && moving && !turning && straight(self.intent) {
            Change::Begin(Kind::Start)
        } else if (self.active() && !turning)
            || self.play.is_some_and(|p| {
                matches!(
                    (p.selection.take.kind, moving),
                    (Kind::Start, false) | (Kind::Stop, true)
                )
            })
        {
            Change::Release
        } else {
            Change::Continue
        }
    }

    pub(super) fn advance(
        &mut self,
        heading: &mut f32,
        pose: &PoseWorkspace,
        motion: &ThirdPerson,
        travel: &Travel,
        support: Option<usize>,
    ) -> Result<()> {
        let mut error = wrap(motion.facing() - *heading);
        let prior = std::mem::replace(&mut self.intent, motion.desired_velocity());
        let active = travel.surface && !travel.rolling;
        if active {
            let data = &assets().steering.catalogue;
            let current = data.sample(pose);
            let last = self.previous.replace(current).unwrap_or(current);
            self.play = self.play.filter(|p| p.tick < p.length);
            match self.change(*heading, motion.facing(), prior) {
                Change::Continue => {}
                Change::Release => self.outgoing = self.play.take().map(|p| (p, 4)),
                Change::Begin(kind) => {
                    if kind == Kind::Turn
                        && let Some(leg) = support
                    {
                        error = pivot(error, *heading, leg, current, motion);
                    }
                    let speed = if kind == Kind::Stop {
                        prior.length()
                    } else {
                        self.intent.length().max(travel.speed)
                    };
                    let angle = if kind == Kind::Turn { error } else { 0. };
                    let selection = data.select(
                        motion,
                        Request {
                            kind,
                            speed,
                            heading: *heading,
                            angle,
                            support,
                            pose: current.motion(last, RATE.get() as f32),
                        },
                    );
                    self.outgoing = self.play.map(|p| (p, 4));
                    self.play = Some(Play::new(selection, *heading, angle, motion)?);
                }
            }
        } else {
            self.previous = None;
            self.play = None;
            self.outgoing = None;
        }
        let previous = *heading;
        self.residual = match &mut self.play {
            Some(p) => p.advance(previous, travel.planar / RATE.get() as f32)?,
            None => Vec3::ZERO,
        };
        let step = if let Some(p) = self.play.filter(|_| self.active()) {
            wrap(p.desired_heading() - previous).clamp(-0.24, 0.24)
        } else if travel.rolling {
            error.clamp(-0.52, 0.52)
        } else {
            (error * 0.3).clamp(-0.16, 0.16)
        };
        *heading = wrap(previous + step);
        let lead = if active { error.clamp(-1., 1.) } else { 0. };
        let lean = if active {
            step * (travel.speed / 4.).min(1.)
        } else {
            0.
        };
        let pitch = if active {
            (travel.speed - self.speed).clamp(-0.6, 0.6)
        } else {
            0.
        };
        self.lead += (lead - self.lead) * 0.32;
        self.lean += (lean - self.lean) * 0.32;
        self.pitch += (pitch - self.pitch) * 0.25;
        self.speed = travel.speed;
        Ok(())
    }

    pub(super) fn pose(
        &mut self,
        data: &Steering,
        base: &LocalBuffer,
        local: &mut LocalBuffer,
    ) -> Result<()> {
        let mut poses = [
            (base.sample(), 1.),
            (base.sample(), 0.),
            (base.sample(), 0.),
        ];
        if let Some((p, remaining)) = self.outgoing {
            let w = p.weight() * smooth(f32::from(remaining) / 5.);
            poses[1] = (p.selection.clip.sample_phase(p.phase())?, w);
            self.outgoing = (remaining > 1).then_some((p, remaining - 1));
        }
        if let Some(p) = self.play {
            poses[2] = (p.selection.clip.sample_phase(p.phase())?, p.weight());
            poses[1].1 *= 1. - poses[2].1;
        }
        poses[0].1 = (1. - poses[1].1 - poses[2].1).max(0.);
        local.mix(&poses)?;
        // Head and shoulders anticipate the pelvis, below the action layers.
        local.rotate_local(
            data.spine,
            [self.pitch * 0.23, -self.lead * 0.13, self.lean * 0.75],
        )?;
        local.rotate_local(data.chest, [0., -self.lead * 0.17, self.lean * 0.42])?;
        local.rotate_local(
            data.neck,
            [
                -self.pitch * 0.15 - (self.speed / 6.2).min(1.) * 0.21,
                -self.lead * 0.32,
                -self.lean * 0.5,
            ],
        )?;
        Ok(())
    }

    pub(super) fn foot(&self, leg: usize, foot: &mut Footbase, sole: Vec3) {
        if let Some(p) = &self.play {
            p.foot(leg, foot, sole);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traveller::{Traveller, WALK, tests::level_ground};
    use sashiko::space::{MotionInput, MotionSettings};

    #[test]
    fn cuts_match_the_loaded_leg_and_speed_without_delaying_control() -> Result<()> {
        let settings = MotionSettings::default();
        let mut supports = [false; 2];
        let mut entries = [false; 6];
        for speed in [WALK, settings.walk, settings.run] {
            let sprint = speed > settings.walk;
            let amount = speed / if sprint { settings.run } else { settings.walk };
            for (at, angle) in [
                (88, -90_f32),
                (98, 90.),
                (108, 180.),
                (108, 179.),
                (120, -179.),
                (133, 135.),
            ] {
                let (world, mut driver) = level_ground()?;
                let mut actor = Traveller::new(0.);
                let mut position = Vec3::ZERO;
                let mut sounds = [None; 2];
                let mut arrivals = 0;
                let (x, z) = angle.to_radians().sin_cos();
                let future = [x * amount, z * amount];
                for tick in 0..at + 72 {
                    let axes = if tick < 12 || tick >= at + 44 {
                        [0.; 2]
                    } else if tick < at {
                        [0., amount]
                    } else {
                        future
                    };
                    let input = MotionInput {
                        axes,
                        sprint,
                        ..Default::default()
                    };
                    let support = actor.balance.support;
                    let before = actor.heading();
                    let input = actor.balance(&world, position, &driver, input);
                    let step = driver.step(&world, &mut position, input, None, |_| true);
                    let sounded = actor.advance(&world, position, &driver, step, false)?;
                    if sounded && (at..at + 30).contains(&tick) {
                        arrivals += 1;
                    }
                    for (heard, foot) in sounds.iter_mut().zip(actor.feet().feet()) {
                        if foot.target.is_none() {
                            *heard = None;
                        } else if actor.footprint == Some(foot.sole) {
                            assert!(
                                heard.is_none(),
                                "twice on the same plant at {speed} m/s, tick {tick}"
                            );
                            *heard = foot.target;
                        }
                    }
                    let expected = match tick {
                        12 => Some(Kind::Start),
                        t if t == at => Some(Kind::Turn),
                        t if t == at + 44 => Some(Kind::Stop),
                        _ => None,
                    };
                    if let Some(kind) = expected {
                        let selection = actor.turn.play.expect("matched take").selection;
                        let take = selection.take;
                        assert_eq!(take.kind, kind);
                        assert_eq!(take.speed, speed);
                        if let Some(leg) = support {
                            assert_eq!(take.leg, leg);
                            if kind == Kind::Turn {
                                supports[leg] = true;
                            }
                        }
                        if kind == Kind::Turn {
                            entries[selection.frame] = true;
                            assert!(wrap(driver.facing() - angle.to_radians()).abs() < 1e-4);
                            assert!(wrap(actor.heading() - driver.facing()).abs() > 1.);
                            assert!(take.yaw * actor.turn.play.unwrap().angle < 0.);
                        }
                    }
                    assert!(wrap(actor.heading() - before).abs() < 0.25);
                    if tick == at + 25 {
                        assert!(wrap(actor.heading() - driver.facing()).abs() < 0.05);
                    }
                }
                assert!(
                    (1..=2).contains(&arrivals),
                    "{arrivals} landings in a half-second turn at {speed} m/s, {angle} degrees"
                );
                assert!(actor.turn.play.is_none() && actor.footprint.is_none());
                actor.reset(0.);
                assert_eq!(actor.pose().joint(0), Traveller::new(0.).pose().joint(0));
                assert!(actor.balance.support.is_none());
            }
        }
        assert_eq!(supports, [true; 2]);
        assert!(entries.into_iter().filter(|&v| v).count() > 1);
        Ok(())
    }
}
