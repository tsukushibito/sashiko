//! Convert cooked skin matrices into skeleton poses at the asset boundary.
mod palette_batch;
use super::{AnimatedModel, AnimationClip, Transform};
use glam::{DMat4, Mat4};
pub use palette_batch::{PaletteBatch, PaletteRequest};
use sashiko_animation::{
    Clip as PoseClip, LocalPose, Playback, PoseBatch, PoseWorkspace, Skeleton,
};
use sashiko_renderer_pbr::PipelineResult;
use std::{num::NonZeroU32, sync::Arc};

pub(super) struct Rig {
    skeleton: Arc<Skeleton>,
    parents: Vec<Option<usize>>,
    bind: Vec<DMat4>,
    inverse_bind: Arc<[Mat4]>,
}

impl Rig {
    pub(super) fn from_bind_joints(
        joints: Vec<sashiko_asset::skin::BindJoint>,
    ) -> PipelineResult<Self> {
        let mut parents = Vec::with_capacity(joints.len());
        let mut bind = Vec::with_capacity(joints.len());
        for joint in joints {
            parents.push(joint.parent);
            bind.push(matrix(Transform::new(joint.transform)?));
        }
        let skeleton = Skeleton::new(parents.clone())?;
        let inverse_bind = bind
            .iter()
            .map(|m| m.inverse().as_mat4())
            .collect::<Arc<[_]>>();
        if inverse_bind
            .iter()
            .any(|m| !m.is_finite() || !m.as_dmat4().inverse().is_finite())
        {
            return Err("inverse bind cannot be represented in single precision".into());
        }
        Ok(Self {
            skeleton,
            parents,
            bind,
            inverse_bind,
        })
    }

    fn clip(
        &self,
        source: AnimationClip<'_>,
        timeline: super::ClipTimeline,
    ) -> PipelineResult<PoseClip> {
        let mut local = Vec::with_capacity(source.poses.len());
        let mut world = vec![DMat4::IDENTITY; source.joints];
        for frame in source.poses.chunks_exact(source.joints) {
            for ((dest, &skin), &bind) in world.iter_mut().zip(frame).zip(&self.bind) {
                *dest = matrix(skin) * bind;
            }
            for (i, &pose) in world.iter().enumerate() {
                let relative = self.parents[i].map_or(pose, |p| world[p].inverse() * pose);
                let basis = [relative.x_axis, relative.y_axis, relative.z_axis]
                    .map(|axis| axis.truncate().try_normalize());
                let [Some(x), Some(y), Some(z)] = basis else {
                    return Err("degenerate joint basis".into());
                };
                if x.dot(y).abs().max(y.dot(z).abs()).max(z.dot(x).abs()) > 1e-4
                    || x.cross(y).dot(z) <= 0.
                {
                    return Err(
                        "joint-local transform requires positive scale without shear".into(),
                    );
                }
                let (scale, rotation, translation) = relative.to_scale_rotation_translation();
                local.push(LocalPose::new(
                    translation.as_vec3().to_array(),
                    rotation.normalize().as_quat().to_array(),
                    scale.as_vec3().to_array(),
                ));
            }
        }
        Ok(PoseClip::from_timeline(
            self.skeleton.clone(),
            local,
            timeline,
        )?)
    }
}

fn matrix(transform: Transform) -> DMat4 {
    Mat4::from_cols_array_2d(&transform.columns()).as_dmat4()
}

impl AnimatedModel {
    /// Extract local frames only for clips the caller will interpolate or combine.
    pub fn prepare_pose_clip(&self, name: &str) -> PipelineResult<PoseClip> {
        let source = self
            .clip(name)
            .ok_or_else(|| format!("unknown clip {name}"))?;
        self.model
            .skeleton
            .clip(source, self.timelines[name].clone())
    }

    /// Resolve once for all display phases that use this clip.
    pub fn prepare_animation(&self, name: &str) -> PipelineResult<PreparedAnimation> {
        let rig = &self.model.skeleton;
        Ok(PreparedAnimation {
            clip: self.prepare_pose_clip(name)?,
            output: PaletteWorkspace {
                workspace: PoseWorkspace::all(&rig.skeleton),
                inverse_bind: rig.inverse_bind.clone(),
                palette: vec![Transform::IDENTITY; self.model.joints],
            },
        })
    }
}

/// Interpolated skeletal clip and a reusable output palette.
pub struct PreparedAnimation {
    clip: PoseClip,
    output: PaletteWorkspace,
}
/// Prepared model-space pose storage and mesh-specific skin palette.
pub struct PaletteWorkspace {
    workspace: PoseWorkspace,
    inverse_bind: Arc<[Mat4]>,
    palette: Vec<Transform>,
}
impl PreparedAnimation {
    /// Borrow the immutable clip and its independent mesh output for stateful playback.
    pub fn rigged(&mut self) -> (&PoseClip, &mut PaletteWorkspace) {
        (&self.clip, &mut self.output)
    }
    pub fn sample(&mut self, tick: u64, rate: NonZeroU32) -> PipelineResult<&[Transform]> {
        self.clip
            .evaluate_at(tick, rate, &mut self.output.workspace)?;
        self.output.palette()
    }
}
impl PaletteWorkspace {
    pub fn evaluate(&mut self, playback: &Playback<'_>) -> PipelineResult<&[Transform]> {
        playback.evaluate_pose(&mut self.workspace)?;
        self.palette()
    }

    fn palette(&mut self) -> PipelineResult<&[Transform]> {
        write_palette(&self.workspace, &self.inverse_bind, &mut self.palette)?;
        Ok(&self.palette)
    }
}
fn write_palette(
    workspace: &PoseWorkspace,
    inverse: &[Mat4],
    palette: &mut [Transform],
) -> Result<(), sashiko_renderer_pbr::core::graph::GraphError> {
    for (i, (dest, &inverse_bind)) in palette.iter_mut().zip(inverse).enumerate() {
        let model = Mat4::from_cols_array_2d(&workspace.joint(i).expect("full skeleton workspace"));
        let cols = (model * inverse_bind).to_cols_array_2d();
        *dest = Transform::new(std::array::from_fn(|row| cols.map(|c| c[row])))?;
    }
    Ok(())
}

/// Four display times of one clip, with independently writable mesh palettes.
pub struct PhaseAnimation {
    clip: PoseClip,
    batch: PoseBatch,
    inverse: Arc<[Mat4]>,
    palettes: [Vec<Transform>; 4],
}
impl PreparedAnimation {
    pub fn into_four_phases(self) -> PhaseAnimation {
        PhaseAnimation {
            batch: PoseBatch::new(&self.output.workspace, 4),
            palettes: std::array::from_fn(|_| {
                vec![Transform::IDENTITY; self.clip.skeleton().joint_count()]
            }),
            inverse: self.output.inverse_bind,
            clip: self.clip,
        }
    }
}
impl PhaseAnimation {
    pub fn sample(
        &mut self,
        ticks: [u64; 4],
        rate: NonZeroU32,
    ) -> PipelineResult<[&[Transform]; 4]> {
        let requests = ticks.map(|t| self.clip.sample_at(t, rate));
        for (out, pose) in self
            .palettes
            .iter_mut()
            .zip(self.batch.evaluate(&requests)?)
        {
            write_palette(pose, &self.inverse, out)?;
        }
        Ok(self.palettes.each_ref().map(Vec::as_slice))
    }
}

#[cfg(all(test, feature = "memory-profiling"))]
mod measurements;
#[cfg(test)]
mod precision;
