use super::{AnimationError, Invalid, Mat4, PoseWorkspace, Quat, Skeleton, Vec3};
use std::sync::Arc;

/// A model-space rigid correction at each selected root. Children inherit
/// the nearest selected ancestor's delta. Each delta is relative to the
/// original pose, so nested chains do not apply a parent correction twice.
pub struct ModelLayer {
    rig: Arc<Skeleton>,
    owner: Box<[Option<usize>]>,
    delta: Vec<Mat4>,
}

impl ModelLayer {
    pub fn new(rig: &Arc<Skeleton>, roots: &[usize]) -> Result<Self, AnimationError> {
        let mut owner = vec![None; rig.joint_count()];
        for (i, &j) in roots.iter().enumerate() {
            if owner
                .get_mut(j)
                .ok_or(Invalid("unknown layer joint"))?
                .replace(i)
                .is_some()
            {
                return Err(Invalid("duplicate layer joint"));
            }
        }
        for &j in &rig.order {
            if owner[j].is_none() {
                owner[j] = rig.parents[j].and_then(|p| owner[p]);
            }
        }
        Ok(Self {
            rig: rig.clone(),
            owner: owner.into_boxed_slice(),
            delta: vec![Mat4::IDENTITY; roots.len()],
        })
    }

    /// Supply the translation and XYZW rotation for a slot in the roots list.
    pub fn set(
        &mut self,
        slot: usize,
        translation: [f32; 3],
        rotation: [f32; 4],
    ) -> Result<(), AnimationError> {
        let t = Vec3::from_array(translation);
        let q = Quat::from_array(rotation);
        if !t.is_finite() || !q.is_normalized() {
            return Err(Invalid("invalid model correction"));
        }
        *self
            .delta
            .get_mut(slot)
            .ok_or(Invalid("unknown correction slot"))? = Mat4::from_rotation_translation(q, t);
        Ok(())
    }

    /// Apply once after evaluating the base pose. Subsets need no extra storage.
    pub fn apply(&self, pose: &mut PoseWorkspace) -> Result<(), AnimationError> {
        if !Arc::ptr_eq(&pose.skeleton, &self.rig) {
            return Err(Invalid("model layer skeleton differs"));
        }
        for (slot, matrix) in pose.layout.slots.iter().zip(&mut pose.matrices) {
            if let Some(i) = self.owner[slot.joint] {
                *matrix = self.delta[i] * *matrix;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descendants_inherit_only_the_nearest_correction_even_in_partial_workspaces() {
        let rig = Skeleton::new(vec![Some(3), Some(0), None, Some(2), Some(0)]).unwrap();
        let mut layer = ModelLayer::new(&rig, &[3, 0]).unwrap();
        for (i, x) in [1., 4.].into_iter().enumerate() {
            layer
                .set(i, [x, 0., 0.], Quat::IDENTITY.to_array())
                .unwrap();
        }
        let mut pose = PoseWorkspace::subset(&rig, &[1]).unwrap();
        layer.apply(&mut pose).unwrap();
        for (j, x) in [4., 4., 0., 1.].into_iter().enumerate() {
            assert_eq!(pose.joint(j).unwrap()[3][0], x);
        }
        assert!(pose.joint(4).is_none());
        assert!(ModelLayer::new(&rig, &[3, 3]).is_err());
    }
}
