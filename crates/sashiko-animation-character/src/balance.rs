//! Pose-derived mass and bounded visual root motion. Neither changes
//! controller position, root tracks, gameplay heading or event timing.
use sashiko_animation::{AnimationError, PoseWorkspace, Skeleton};
use sashiko_math::Vec3;
use std::sync::Arc;

/// A body part with its centre a fraction of the way from the first joint
/// to the second. Weights may be in kg or relative units.
#[derive(Clone, Copy)]
pub struct Segment {
    pub joints: [usize; 2],
    pub fraction: f32,
    pub mass: f32,
}

/// Precombine shared endpoints for a single weighted sum in each final pose.
pub struct MassDistribution {
    rig: Arc<Skeleton>,
    points: Box<[(usize, f32)]>,
}

impl MassDistribution {
    pub fn new(rig: &Arc<Skeleton>, parts: &[Segment]) -> Result<Self, AnimationError> {
        let mut weights = vec![0.; rig.joint_count()];
        for &Segment {
            joints: [a, b],
            fraction,
            mass,
        } in parts
        {
            if a >= weights.len()
                || b >= weights.len()
                || !(0.0..=1.0).contains(&fraction)
                || !mass.is_finite()
                || mass <= 0.
            {
                return Err(AnimationError::Invalid("invalid mass segment"));
            }
            weights[a] += mass * (1. - fraction);
            weights[b] += mass * fraction;
        }
        let sum = weights.iter().sum::<f32>();
        if !sum.is_finite() || sum <= 0. {
            return Err(AnimationError::Invalid("invalid total mass"));
        }
        let points = weights
            .into_iter()
            .enumerate()
            .filter(|&(_, w)| w > 0.)
            .map(|(j, w)| (j, w / sum))
            .collect();
        Ok(Self {
            rig: rig.clone(),
            points,
        })
    }

    /// Model-space centre, including current action layers and IK. A partial
    /// workspace must contain every joint that has non-zero mass.
    pub fn centre(&self, pose: &PoseWorkspace) -> Option<Vec3> {
        if !Arc::ptr_eq(&self.rig, pose.skeleton()) {
            return None;
        }
        let mut result = Vec3::ZERO;
        for &(joint, weight) in &self.points {
            let [x, y, z, _] = pose.joint(joint)?[3];
            result += Vec3::new(x, y, z) * weight;
        }
        Some(result)
    }
}

/// Horizontal separation of the displayed root from its controller in
/// world axes. Supply the same platform-relative displacement for both.
#[derive(Clone, Copy, Default, Debug)]
pub struct RootOffset(Vec3);

impl RootOffset {
    pub fn metres(&self) -> Vec3 {
        self.0
    }

    /// Accumulate the difference between the intended visible step and
    /// actual controller travel. Return toward a balance target with exponential
    /// decay. The limit is a radius, independent of travel direction.
    pub fn advance(&mut self, residual: Vec3, target: Vec3, limit: f32, half_lives: f32) -> Vec3 {
        let carry = (-half_lives.max(0.)).exp2();
        let d = self.0 + residual;
        let next = d + (target - d) * (1. - carry);
        let planar = Vec3::new(next.x(), 0., next.z());
        let squared = planar.dot(planar);
        let radius = limit.max(0.);
        self.0 = if squared > radius * radius {
            planar * (radius / squared.sqrt())
        } else {
            planar
        };
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_animation::LocalBuffer;

    #[test]
    fn weighted_endpoints_follow_the_evaluated_hierarchy_and_root() {
        let rig = Skeleton::new(vec![None, Some(0), Some(1)]).unwrap();
        let mut local = LocalBuffer::new(&rig);
        let mut pose = PoseWorkspace::all(&rig);
        let mut parts = [
            Segment {
                joints: [0, 1],
                fraction: 0.5,
                mass: 3.,
            },
            Segment {
                joints: [1, 2],
                fraction: 0.25,
                mass: 1.,
            },
        ];
        let mass = MassDistribution::new(&rig, &parts).unwrap();
        local.translate_local(0, [1., 0., -1.]).unwrap();
        local.translate_local(1, [0., 2., 0.]).unwrap();
        local.translate_local(2, [4., 0., 0.]).unwrap();
        local.sample().evaluate(&mut pose).unwrap();
        assert_eq!(mass.centre(&pose), Some(Vec3::new(1.25, 1.25, -1.)));
        parts[0].mass = f32::NAN;
        assert!(MassDistribution::new(&rig, &parts).is_err());
        assert!(MassDistribution::new(&rig, &[]).is_err());
    }

    #[test]
    fn root_drift_is_bounded_radially_and_fades_at_the_same_rate_with_substeps() {
        let mut offset = RootOffset::default();
        let p = offset.advance(Vec3::ONE, Vec3::ZERO, 0.14, 0.);
        assert!((p.length() - 0.14).abs() < 1e-6 && p.y() == 0.);
        let mut sub = offset;
        let step = offset.advance(Vec3::ZERO, Vec3::ZERO, 0.14, 1.);
        for _ in 0..4 {
            sub.advance(Vec3::ZERO, Vec3::ZERO, 0.14, 0.25);
        }
        assert!((step - sub.metres()).length() < 1e-6);
        assert!((step - p * 0.5).length() < 1e-6);
    }
}
