//! Deterministic motion matching for short lists of entry frames. Index once
//! per rig. Only features are scanned at run time, never clips or skeletons.
//! Positions are metres in the current model frame, +Y up and +Z forward.
use sashiko_animation::{AnimationError, Clip as PoseClip, PoseWorkspace, Skeleton};
use sashiko_math::Vec3;
use std::{ops::Range, sync::Arc};

/// A future displacement and unit facing in the current frame.
#[derive(Clone, Copy, Debug)]
pub struct PathPoint {
    pub displacement: Vec3,
    pub facing: Vec3,
}

/// Model-space landmarks, usually the pelvis and two ankles. Keep the
/// previous sample per actor, resetting it after teleportation.
#[derive(Clone, Copy, Debug)]
pub struct Landmarks<const J: usize = 3>(pub [Vec3; J]);

impl<const J: usize> Landmarks<J> {
    pub fn motion(self, previous: Self, hz: f32) -> MotionPose<J> {
        MotionPose {
            positions: self,
            velocities: std::array::from_fn(|i| (self.0[i] - previous.0[i]) * hz),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MotionPose<const J: usize = 3> {
    pub positions: Landmarks<J>,
    /// In-place joint velocities in m/s, without root motion or platform carry.
    pub velocities: [Vec3; J],
}

/// Multipliers for squared feature differences. Scale positions and velocities
/// inversely with the square of the character size for a different scale.
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    pub position: f32,
    pub velocity: f32,
    pub displacement: f32,
    pub facing: f32,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            position: 4.,
            velocity: 0.012,
            displacement: 1.,
            facing: 1.,
        }
    }
}

pub struct Query<const J: usize = 3, const H: usize = 3> {
    pub pose: MotionPose<J>,
    pub path: [PathPoint; H],
    pub weights: Weights,
}

struct Entry<const J: usize, const H: usize> {
    pose: MotionPose<J>,
    path: [PathPoint; H],
}

fn squared(d: Vec3) -> f32 {
    d.dot(d)
}

impl<const J: usize, const H: usize> Entry<J, H> {
    fn cost(&self, q: &Query<J, H>) -> f32 {
        let w = q.weights;
        let mut cost = 0.;
        for i in 0..J {
            cost += w.position * squared(self.pose.positions.0[i] - q.pose.positions.0[i])
                + w.velocity * squared(self.pose.velocities[i] - q.pose.velocities[i]);
        }
        for (sample, requested) in self.path.iter().zip(&q.path) {
            cost += w.displacement * squared(sample.displacement - requested.displacement)
                + w.facing * squared(sample.facing - requested.facing);
        }
        cost
    }
}

struct Take<T, const J: usize, const H: usize> {
    tag: T,
    clip: Arc<PoseClip>,
    first: usize,
    entries: Box<[Entry<J, H>]>,
}

pub struct Match<'a, T> {
    pub tag: &'a T,
    pub clip: &'a PoseClip,
    pub frame: usize,
    pub cost: f32,
}

/// Exact search over J landmarks and H future path samples. Both counts
/// are inferred from the arrays passed to [MotionIndex::new]. The application
/// chooses the eligible ranges and their metadata (stance, style, action).
pub struct MotionIndex<T, const J: usize = 3, const H: usize = 3> {
    rig: Arc<Skeleton>,
    joints: [usize; J],
    seconds: [f32; H],
    takes: Vec<Take<T, J, H>>,
}

impl<T, const J: usize, const H: usize> MotionIndex<T, J, H> {
    /// List the joints in query order, and the prediction horizons in
    /// increasing seconds. Neither list may be empty.
    pub fn new(
        rig: &Arc<Skeleton>,
        joints: [usize; J],
        seconds: [f32; H],
    ) -> Result<Self, AnimationError> {
        if J == 0
            || H == 0
            || joints.iter().any(|&j| j >= rig.joint_count())
            || !seconds.into_iter().all(|t| t.is_finite() && t > 0.)
            || !seconds.windows(2).all(|pair| pair[0] < pair[1])
        {
            return Err(AnimationError::Invalid(
                "invalid matching landmarks or horizons",
            ));
        }
        Ok(Self {
            rig: rig.clone(),
            joints,
            seconds,
            takes: Vec::new(),
        })
    }

    /// A partial pose must include all requested landmarks.
    pub fn sample(&self, pose: &PoseWorkspace) -> Option<Landmarks<J>> {
        if !Arc::ptr_eq(pose.skeleton(), &self.rig) {
            return None;
        }
        let mut positions = [Vec3::ZERO; J];
        for (dst, &joint) in positions.iter_mut().zip(&self.joints) {
            let [x, y, z, _] = pose.joint(joint)?[3];
            *dst = Vec3::new(x, y, z);
        }
        Some(Landmarks(positions))
    }

    /// Extract features at native sample times. A one-shot holds its final
    /// root transform at horizons past its end. Loops include cycle travel.
    pub fn insert(
        &mut self,
        tag: T,
        clip: Arc<PoseClip>,
        frames: Range<usize>,
    ) -> Result<(), AnimationError> {
        let timeline = clip.timeline();
        if !Arc::ptr_eq(clip.skeleton(), &self.rig)
            || frames.is_empty()
            || frames.end > timeline.frames()
        {
            return Err(AnimationError::Invalid(
                "invalid matching clip or frame range",
            ));
        }
        let count = timeline.frames();
        let hz = timeline.sample_rate();
        let mut scratch = PoseWorkspace::subset(&self.rig, &self.joints)?;
        let mut read = |frame: usize| -> Result<_, AnimationError> {
            clip.sample_at(frame as u64, hz).evaluate(&mut scratch)?;
            Ok(self.sample(&scratch).expect("prepared full pose"))
        };
        let first = frames.start;
        let mut prev = match first {
            0 if timeline.is_looping() => Some(read(count - 1)?),
            0 => None,
            _ => Some(read(first - 1)?),
        };
        let mut entries = Vec::with_capacity(frames.len());
        for frame in frames {
            let current = read(frame)?;
            let pose = current.motion(prev.replace(current).unwrap_or(current), hz.get() as f32);
            let mut path = [PathPoint {
                displacement: Vec3::ZERO,
                facing: Vec3::Z,
            }; H];
            let phase = frame as f64 / count as f64;
            for (point, dt) in path.iter_mut().zip(self.seconds) {
                let ahead = f64::from(dt) * f64::from(hz.get()) / count as f64;
                let motion = timeline.phase_motion(phase, phase + ahead)?;
                let [x, _, z] = motion.translation;
                let (sin, cos) = (motion.yaw as f32).sin_cos();
                point.displacement = Vec3::new(x as f32, 0., z as f32);
                point.facing = Vec3::new(sin, 0., cos);
            }
            entries.push(Entry { pose, path });
        }
        self.takes.push(Take {
            tag,
            clip,
            first,
            entries: entries.into_boxed_slice(),
        });
        Ok(())
    }

    /// Return a per-take penalty or None to exclude a take. Equal costs keep
    /// insertion order and then the earliest frame. No allocations or updates.
    pub fn search(
        &self,
        query: &Query<J, H>,
        mut bias: impl FnMut(&T) -> Option<f32>,
    ) -> Option<Match<'_, T>> {
        let mut best = None;
        let mut limit = f32::INFINITY;
        for take in &self.takes {
            let Some(penalty) = bias(&take.tag) else {
                continue;
            };
            for (offset, entry) in take.entries.iter().enumerate() {
                let cost = penalty + entry.cost(query);
                if cost < limit {
                    limit = cost;
                    best = Some(Match {
                        tag: &take.tag,
                        clip: &take.clip,
                        frame: take.first + offset,
                        cost,
                    });
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_animation::LocalPose;
    use std::num::NonZeroU32;

    #[test]
    fn landmarks_and_horizons_can_have_different_lengths() {
        let rig = Skeleton::new(vec![None, Some(0), Some(0)]).unwrap();
        let mut index = MotionIndex::new(&rig, [2], [0.1, 0.2]).unwrap();
        let clip = PoseClip::new(
            rig.clone(),
            vec![LocalPose::IDENTITY; 6],
            NonZeroU32::new(10).unwrap(),
            false,
            vec![],
            vec![[0., 0., 0.], [0., 0., 0.1], [0., 0., 0.25]],
        )
        .unwrap();
        index.insert((), Arc::new(clip), 1..2).unwrap();
        let other = PoseWorkspace::subset(&rig, &[1]).unwrap();
        assert!(index.sample(&other).is_none());
        let pose = index
            .sample(&PoseWorkspace::subset(&rig, &[2]).unwrap())
            .unwrap();
        let query = Query {
            pose: pose.motion(pose, 10.),
            // Both horizons reach the end and hold the last displacement.
            path: [PathPoint {
                displacement: Vec3::Z * 0.15,
                facing: Vec3::Z,
            }; 2],
            weights: Weights::default(),
        };
        let found = index.search(&query, |_| Some(0.)).unwrap();
        assert_eq!(found.frame, 1);
        assert!(found.cost < 1e-8);
    }

    #[test]
    fn a_path_changes_the_take_and_a_pose_changes_the_entry_frame() {
        let rig = Skeleton::new(vec![None, Some(0), Some(0)]).unwrap();
        let mut index = MotionIndex::new(&rig, [0, 1, 2], [0.1, 0.2, 0.3]).unwrap();
        for sign in [-1, 1] {
            let mut poses = vec![LocalPose::IDENTITY; 18];
            poses[4] = LocalPose::new([0.2, 0., 0.], [0., 0., 0., 1.], [1.; 3]);
            let path = (0..=6)
                .map(|i| [f64::from(i * sign) / 10., 0., 0.])
                .collect();
            let clip = PoseClip::new(
                rig.clone(),
                poses,
                NonZeroU32::new(10).unwrap(),
                false,
                vec![],
                path,
            )
            .unwrap();
            index.insert(sign, Arc::new(clip), 0..2).unwrap();
        }
        let rest = Landmarks([Vec3::ZERO; 3]);
        let mut q = Query {
            pose: rest.motion(rest, 10.),
            path: [0.1, 0.2, 0.3].map(|x| PathPoint {
                displacement: Vec3::X * x,
                facing: Vec3::Z,
            }),
            weights: Weights::default(),
        };
        let m = index.search(&q, |_| Some(0.)).unwrap();
        assert_eq!((*m.tag, m.frame), (1, 0));
        for point in &mut q.path {
            point.displacement = -point.displacement;
        }
        assert_eq!(*index.search(&q, |_| Some(0.)).unwrap().tag, -1);
        let mut raised = rest;
        raised.0[1] = Vec3::X * 0.2;
        q.pose = raised.motion(rest, 10.);
        let m = index.search(&q, |_| Some(0.)).unwrap();
        assert_eq!((*m.tag, m.frame), (-1, 1));
        assert!(index.search(&q, |_| None).is_none());
        let other = Skeleton::new(vec![None, Some(0), Some(0)]).unwrap();
        assert!(index.sample(&PoseWorkspace::all(&other)).is_none());
    }
}
