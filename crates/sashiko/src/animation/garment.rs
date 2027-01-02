//! Model-space cloth corrections between IK and skin palette evaluation.
use super::{AnimationError, ModelLayer, PoseWorkspace, Skeleton};
use crate::math::{Pose3, Vec3};
use crate::physics::cloth::ClothAsset;
use AnimationError::Invalid;
use glam::{Quat, Vec3 as V};
use std::sync::Arc;

/// A joint follows the segment from start to end. For a tube supply a particle
/// on the next chain at the same row to resolve twist.
#[derive(Clone, Copy)]
pub struct Bone {
    pub joint: usize,
    pub start: usize,
    pub end: usize,
    pub neighbor: Option<usize>,
}

pub struct Garment {
    layer: ModelLayer,
    bones: Box<[Bone]>,
    count: usize,
}

impl Garment {
    pub fn new(
        rig: &Arc<Skeleton>,
        asset: &ClothAsset,
        bones: &[Bone],
    ) -> Result<Self, AnimationError> {
        let particles = asset.particles();
        let point = |i: usize| {
            particles
                .get(i)
                .map(|p| p.rest)
                .ok_or(Invalid("unknown garment particle"))
        };
        for b in bones {
            let origin = point(b.start)?;
            let axis = point(b.end)? - origin;
            if axis == Vec3::ZERO
                || b.neighbor
                    .map(point)
                    .transpose()?
                    .is_some_and(|p| axis.cross(p - origin) == Vec3::ZERO)
            {
                return Err(Invalid("degenerate garment bone"));
            }
        }
        let joints: Vec<_> = bones.iter().map(|b| b.joint).collect();
        Ok(Self {
            layer: ModelLayer::new(rig, &joints)?,
            bones: bones.into(),
            count: particles.len(),
        })
    }

    /// Both slices are world-space positions at the same display time.
    /// Pass a freshly evaluated pose and its rigid model-to-world transform.
    pub fn apply(
        &mut self,
        pose: &mut PoseWorkspace,
        root: Pose3,
        animated: &[Vec3],
        simulated: &[Vec3],
    ) -> Result<(), AnimationError> {
        if animated.len() != self.count || simulated.len() != self.count {
            return Err(Invalid("garment particle count"));
        }
        let inv = Quat::from_array(root.rotation.into()).conjugate();
        let model = |p: Vec3| inv * V::from_array((p - root.translation).into());
        for (slot, b) in self.bones.iter().enumerate() {
            let from = model(animated[b.start]);
            let to = model(simulated[b.start]);
            let axis = (model(animated[b.end]) - from)
                .try_normalize()
                .ok_or(Invalid("collapsed animated bone"))?;
            let target = model(simulated[b.end]) - to;
            if !target.is_finite() {
                return Err(Invalid("invalid simulated bone"));
            }
            // A folded segment has no direction. Keep the authored orientation.
            let aim = target.try_normalize().unwrap_or(axis);
            let mut q = Quat::from_rotation_arc(axis, aim);
            if let Some(i) = b.neighbor {
                let old = q * (model(animated[i]) - from);
                let new = model(simulated[i]) - to;
                if !old.is_finite() || !new.is_finite() {
                    return Err(Invalid("invalid garment neighbor"));
                }
                if let (Some(u), Some(v)) = (
                    aim.cross(old).try_normalize(),
                    aim.cross(new).try_normalize(),
                ) {
                    let roll = aim.dot(u.cross(v)).atan2(u.dot(v));
                    q = (Quat::from_axis_angle(aim, roll) * q).normalize();
                }
            }
            self.layer.set(slot, (to - q * from).into(), q.into())?;
        }
        self.layer.apply(pose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::cloth::{Fabric, Particle};

    #[test]
    fn rest_is_identity_and_neighbor_sets_roll_without_scaling() {
        let rig = Skeleton::new(vec![None, Some(0)]).unwrap();
        let p = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::X + Vec3::Y];
        let asset = ClothAsset::strip(
            &p.map(|rest| Particle {
                rest,
                backstop: None,
                max_distance: 1.,
            }),
            2,
            Fabric::default(),
        )
        .unwrap();
        let mut mapping = Garment::new(
            &rig,
            &asset,
            &[
                Bone {
                    joint: 0,
                    start: 0,
                    end: 2,
                    neighbor: Some(1),
                },
                Bone {
                    joint: 1,
                    start: 1,
                    end: 3,
                    neighbor: None,
                },
            ],
        )
        .unwrap();
        let mut pose = PoseWorkspace::all(&rig);
        let identity = pose.joint(0).unwrap();
        mapping.apply(&mut pose, Pose3::IDENTITY, &p, &p).unwrap();
        for j in 0..2 {
            assert_eq!(pose.joint(j).unwrap(), identity);
        }
        let mut moved = p;
        moved[1] = Vec3::Z;
        moved[2] = Vec3::Y * 2.;
        moved[3] = Vec3::Z + Vec3::X;
        mapping
            .apply(&mut pose, Pose3::IDENTITY, &p, &moved)
            .unwrap();
        assert!((pose.joint(0).unwrap()[0][2] - 1.).abs() < 1e-5);
        assert_eq!(pose.joint(0).unwrap()[1], identity[1]);
        assert!((pose.joint(1).unwrap()[1][0] - 1.).abs() < 1e-5);
    }
}
