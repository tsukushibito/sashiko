//! Connect imported model resources to a prepared animation skeleton.
use super::{MeshBinding, MotionRig, PipelineResult, PoseWorkspace, Transform};
use sashiko_asset::Equipment;
use sashiko_asset_renderer::model::LoadedModel;
use sashiko_renderer_pbr::{
    material::MaterialHandle,
    mesh::{Meshes, SkinPoseId},
    model::ModelInstance,
};
use std::sync::Arc;

/// Share one batch across actors and static props. Create instances before
/// preparing the renderer so all poses are included in the allocation plan.
/// Use the batch's material templates when loading the reviewed PBR shaders.
/// After upload, keep the returned assets alive and update poses through
/// their mesh registry.
pub type ModelLoad = sashiko_asset_renderer::model::ModelLoad<MeshBinding>;

/// Shared immutable geometry and palettes. Static models require no rig.
pub struct DrawableModel(Arc<LoadedModel<MeshBinding>>);

impl DrawableModel {
    /// Pass the rig from the prepared motion set, or None for static props.
    /// The replacement callback receives the zero-based catalog primitive
    /// index. Return None to use its authored material and textures.
    pub fn load(
        batch: &mut ModelLoad,
        source: &Equipment,
        rig: Option<&Arc<MotionRig>>,
        replace: impl FnMut(usize) -> Option<MaterialHandle>,
    ) -> PipelineResult<Self> {
        if source.rig.map(|r| r.hash) != rig.map(|r| r.id()) {
            return Err("model and motion rig differ".into());
        }
        let model = batch.add(source, replace, |mesh, skin| {
            MeshBinding::new(rig.ok_or("skin without a rig")?, mesh, skin)
        })?;
        if model
            .skins
            .iter()
            .any(|(_, binding)| !rig.is_some_and(|r| std::ptr::eq(binding.rig(), r.as_ref())))
        {
            return Err("use one animation library per model batch".into());
        }
        Ok(Self(Arc::new(model)))
    }

    pub fn distant_material(&self, primitive: usize) -> Option<MaterialHandle> {
        self.0.distant.get(primitive).copied().flatten()
    }

    /// Create independent poses once at setup. Include the instance in
    /// SceneAssets::add_model before drawing.
    pub fn instantiate(&self, meshes: &mut Meshes) -> PipelineResult<ModelPose> {
        let mut instance = self.0.model.instantiate();
        let mut poses = Vec::with_capacity(self.0.skins.len());
        let mut count = 0;
        for (mesh, skin) in &self.0.skins {
            let pose = match meshes.create_pose(*mesh) {
                Ok(pose) => pose,
                Err(e) => {
                    for pose in poses {
                        meshes.remove_pose(pose);
                    }
                    return Err(e.into());
                }
            };
            instance.set_pose(*mesh, Some(pose))?;
            poses.push(pose);
            count = count.max(skin.palette_len());
        }
        Ok(ModelPose {
            instance,
            model: self.0.clone(),
            poses,
            palette: vec![Transform::IDENTITY; count],
        })
    }
}

/// One material slot per primitive. Use instance.set_material for
/// per-instance substitutions with a matching vertex layout.
pub struct ModelPose {
    pub instance: ModelInstance,
    model: Arc<LoadedModel<MeshBinding>>,
    poses: Vec<SkinPoseId>,
    palette: Vec<Transform>,
}

impl ModelPose {
    /// After evaluating this instance's motion, reuse its palette scratch
    /// across all distinct skinned meshes and all passes.
    pub fn update(&mut self, meshes: &mut Meshes, workspace: &PoseWorkspace) -> PipelineResult<()> {
        for ((_, binding), &pose) in self.model.skins.iter().zip(&self.poses) {
            let palette = &mut self.palette[..binding.palette_len()];
            binding.write_palette(workspace, palette)?;
            meshes.set_joint_transforms(pose, palette)?;
        }
        Ok(())
    }

    pub fn poses(&self) -> &[SkinPoseId] {
        &self.poses
    }

    pub fn release(self, meshes: &mut Meshes) {
        for id in self.poses {
            meshes.remove_pose(id);
        }
    }
}
