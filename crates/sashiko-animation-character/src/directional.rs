//! A fixed-tick blend field over resolved actor-local velocity.
use sashiko_animation::{
    AnimationError, AnimationError::Invalid, BlendSpace, Clip, ClipTimeline, JointMask,
    LocalBuffer, PhaseMap, Skeleton,
};
use std::{num::NonZeroU32, sync::Arc};

pub struct AirClips {
    pub takeoff: Arc<Clip>,
    pub airborne: Arc<Clip>,
    pub landing: Arc<Clip>,
}

struct Point {
    clip: Arc<Clip>,
    map: Option<PhaseMap>,
    idle: bool,
}

/// Reusable 2D velocity samples in metres/second. The origin advances by
/// time. Other points use a common gait phase and corresponding markers.
pub struct DirectionalSet {
    rig: Arc<Skeleton>,
    field: BlendSpace,
    points: Vec<Point>,
    flight: Option<AirClips>,
    full: JointMask,
}

impl DirectionalSet {
    pub fn new(
        reference: &ClipTimeline,
        points: Vec<([f32; 2], Arc<Clip>)>,
        triangles: Vec<[usize; 3]>,
        flight: Option<AirClips>,
    ) -> Result<Arc<Self>, AnimationError> {
        let rig = points
            .first()
            .ok_or(Invalid("empty velocity field"))?
            .1
            .skeleton()
            .clone();
        let field = BlendSpace::new(points.iter().map(|(v, _)| *v).collect(), triangles)?;
        if !reference.is_looping()
            || points.iter().any(|(_, clip)| {
                !Arc::ptr_eq(clip.skeleton(), &rig) || !clip.timeline().is_looping()
            })
            || flight.as_ref().is_some_and(|f| {
                [&f.takeoff, &f.airborne, &f.landing]
                    .iter()
                    .any(|clip| !Arc::ptr_eq(clip.skeleton(), &rig))
                    || f.landing.timeline().is_looping()
                    || f.takeoff.timeline().is_looping()
                    || !f.airborne.timeline().is_looping()
            })
        {
            return Err(Invalid("incompatible directional clips"));
        }
        let points = points
            .into_iter()
            .map(|(v, clip)| Point {
                map: PhaseMap::between(reference, clip.timeline()),
                clip,
                idle: v == [0., 0.],
            })
            .collect();
        Ok(Arc::new(Self {
            full: JointMask::new(&rig, vec![1.; rig.joint_count()])?,
            rig,
            field,
            points,
            flight,
        }))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TravelState {
    Ground,
    Takeoff,
    Airborne,
    Landing,
}

pub struct DirectionalPose {
    set: Arc<DirectionalSet>,
    state: TravelState,
    rate: NonZeroU32,
    elapsed: u64,
    clock: u64,
    velocity: [f32; 2],
    transition: u16,
    remaining: u16,
    frozen: LocalBuffer,
    pose: LocalBuffer,
}

impl DirectionalPose {
    pub fn new(set: Arc<DirectionalSet>, rate: NonZeroU32, transition_ticks: u16) -> Self {
        Self {
            state: TravelState::Ground,
            rate,
            elapsed: 0,
            clock: 0,
            velocity: [0.; 2],
            transition: transition_ticks,
            remaining: 0,
            frozen: LocalBuffer::new(&set.rig),
            pose: LocalBuffer::new(&set.rig),
            set,
        }
    }
    pub fn state(&self) -> TravelState {
        self.state
    }
    pub fn reset(&mut self) {
        self.state = TravelState::Ground;
        self.clock = 0;
        self.elapsed = 0;
        self.velocity = [0.; 2];
        self.remaining = 0;
    }

    fn next(&self, grounded: bool, rising: bool) -> TravelState {
        use TravelState::*;
        let Some(f) = &self.set.flight else {
            return Ground;
        };
        match (self.state, grounded) {
            (Takeoff | Airborne, true) => Landing,
            (Landing, true) if !f.landing.timeline().finished_at(self.elapsed, self.rate) => {
                Landing
            }
            (_, true) => Ground,
            (Ground | Landing, false) if rising => Takeoff,
            (Takeoff, false) if !f.takeoff.timeline().finished_at(self.elapsed, self.rate) => {
                Takeoff
            }
            (_, false) => Airborne,
        }
    }

    /// Update exactly once per simulation tick. A new transition captures
    /// the currently visible blended base, even during an earlier transition.
    pub fn advance(
        &mut self,
        velocity: [f32; 2],
        grounded: bool,
        rising: bool,
        phase: f64,
    ) -> Result<&LocalBuffer, AnimationError> {
        if !velocity.iter().all(|v| v.is_finite()) || !(0.0..=1.0).contains(&phase) {
            return Err(Invalid("invalid directional input"));
        }
        let next = self.next(grounded, rising);
        if self.state != next {
            if self.clock > 0 && self.transition != 0 {
                std::mem::swap(&mut self.frozen, &mut self.pose);
                self.remaining = self.transition;
            }
            self.elapsed = 0;
            self.state = next;
        }
        // Ease planar changes without modifying the collision or gait clock.
        let blend = if self.clock == 0 || self.transition == 0 {
            1.
        } else {
            2. / (f32::from(self.transition) + 1.)
        };
        for (old, new) in self.velocity.iter_mut().zip(velocity) {
            *old = *old * (1. - blend) + new * blend;
            if old.abs() < 1e-3 {
                *old = 0.;
            }
        }
        if let Some(f) = &self.set.flight
            && self.state != TravelState::Ground
        {
            let clip = match self.state {
                TravelState::Takeoff => &f.takeoff,
                TravelState::Airborne => &f.airborne,
                TravelState::Landing => &f.landing,
                TravelState::Ground => unreachable!(),
            };
            self.pose
                .mix(&[(clip.interpolated_at(self.elapsed, self.rate), 1.)])?;
        } else {
            let [a, b, c] = self.set.field.weights(self.velocity)?;
            let sample = |(index, w): (usize, f32)| {
                let p = &self.set.points[index];
                let value = if p.idle {
                    p.clip.interpolated_at(self.clock, self.rate)
                } else {
                    let phase = p
                        .map
                        .as_ref()
                        .map_or(phase, |map| map.map(phase).rem_euclid(1.));
                    p.clip.sample_phase(phase)?
                };
                Ok::<_, AnimationError>((value, w))
            };
            self.pose.mix(&[sample(a)?, sample(b)?, sample(c)?])?;
        }
        if self.remaining > 0 {
            self.remaining -= 1;
            self.pose.overlay(
                self.frozen.sample(),
                &self.set.full,
                f32::from(self.remaining) / f32::from(self.transition),
            )?;
        }
        self.clock = self.clock.saturating_add(1);
        self.elapsed = self.elapsed.saturating_add(1);
        Ok(&self.pose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_animation::{LocalPose, PoseWorkspace};

    #[test]
    fn idle_uses_time_motion_uses_phase_and_transitions_are_interruptible() {
        let rig = Skeleton::new(vec![None]).unwrap();
        let rate = NonZeroU32::MIN;
        let clip = |x, looping| {
            Arc::new(
                Clip::new(
                    rig.clone(),
                    [x, x + 1.]
                        .map(|x| LocalPose::new([x, 0., 0.], [0., 0., 0., 1.], [1.; 3]))
                        .to_vec(),
                    rate,
                    looping,
                    vec![],
                    vec![],
                )
                .unwrap(),
            )
        };
        let walk = clip(2., true);
        let set = DirectionalSet::new(
            walk.timeline(),
            vec![
                ([0., 0.], clip(0., true)),
                ([0., 2.], walk.clone()),
                ([1., 0.], clip(4., true)),
            ],
            vec![[0, 1, 2]],
            Some(AirClips {
                takeoff: clip(6., false),
                airborne: clip(8., true),
                landing: clip(10., false),
            }),
        )
        .unwrap();
        let mut pose = PoseWorkspace::all(&rig);
        let mut playback = DirectionalPose::new(set, rate, 2);
        let mut value = |player: &mut DirectionalPose, v, g, rising, phase| {
            player
                .advance(v, g, rising, phase)
                .unwrap()
                .sample()
                .evaluate(&mut pose)
                .unwrap();
            pose.joint(0).unwrap()[3][0]
        };
        assert_eq!(value(&mut playback, [0.; 2], true, false, 0.5), 0.);
        assert_eq!(value(&mut playback, [0.; 2], true, false, 0.5), 1.);
        playback.reset();
        assert_eq!(value(&mut playback, [0., 2.], true, false, 0.5), 3.);
        assert_eq!(value(&mut playback, [0.; 2], false, true, 0.), 4.5);
        assert_eq!(playback.state(), TravelState::Takeoff);
        assert_eq!(value(&mut playback, [0.; 2], true, false, 0.), 7.25);
        assert_eq!(playback.state(), TravelState::Landing);
        value(&mut playback, [0.; 2], false, false, 0.);
        assert_eq!(playback.state(), TravelState::Airborne);
        assert!(playback.advance([f32::NAN, 0.], true, false, 0.).is_err());
        assert_eq!(playback.state(), TravelState::Airborne);
    }
}
