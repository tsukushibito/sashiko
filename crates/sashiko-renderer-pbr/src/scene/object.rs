//! Per-instance controls for the standard material and lighting models.
use crate::{
    core::graph::GraphError,
    geometry::Transform,
    instance::MotionId,
    mesh::{MeshHandle, SkinPoseId},
};

/// Surface lighting is valid for the mesh and world pose used by the baker.
#[derive(Clone, Copy, Debug)]
pub struct StaticPlacement {
    id: u32,
    mesh: MeshHandle,
    transform: Transform,
}
/// Select the mesh-space proxy asset once per instance, independently of the visible LOD.
#[derive(Clone, Copy, Debug, Default)]
pub enum IndirectShadowSource {
    #[default]
    Mesh,
    Disabled,
    Model {
        mesh: MeshHandle,
        pose: Option<SkinPoseId>,
    },
}

/// When a previously rendered shadow may be reused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadowUpdate {
    #[default]
    Immediate,
    /// For rigid shadow-only leaf proxies. Wind and complementary coverage
    /// may lag by one accepted submission on the two coarsest virtual levels.
    InterleaveFoliage,
}

/// Stable motion identity for clipped ranges of one rigid mesh at one transform.
/// Reserve successive instance IDs starting at `first`, including a range at
/// index zero each frame. Increase the generation when reusing the group.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RigidMotion {
    first: MotionId,
}

impl RigidMotion {
    pub fn new(first: MotionId) -> Self {
        Self { first }
    }

    /// Give the range a unique draw ID and share the first range's previous
    /// model. Posed meshes need per-draw motion IDs and exact index ranges.
    pub fn part(self, mut draw: RenderObject, index: u32) -> Result<RenderObject, GraphError> {
        if draw.pose.is_some() {
            return Err(GraphError::invalid_input(
                "rigid motion requires an unposed mesh",
            ));
        }
        let instance = self
            .first
            .instance
            .checked_add(u64::from(index))
            .ok_or_else(|| GraphError::invalid_input("motion instance id overflow"))?;
        draw.surface.rigid_motion = Some(RigidPart {
            instance,
            generation: self.first.generation,
            index,
        });
        Ok(draw.with_motion(MotionId {
            instance,
            ..self.first
        }))
    }
}

#[derive(Clone, Copy, Debug)]
struct RigidPart {
    instance: u64,
    generation: u32,
    index: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceInstance {
    pub character: crate::material::CharacterControls,
    pub lightmap: Option<StaticPlacement>,
    pub indirect_shadow_source: IndirectShadowSource,
    rigid_motion: Option<RigidPart>,
    pub shadow_update: ShadowUpdate,
}

impl SurfaceInstance {
    pub(crate) fn rigid_group(&self, id: MotionId) -> Option<MotionId> {
        // Reassigning a generic instance's motion ID detaches the part.
        let part = self.rigid_motion?;
        (part.instance == id.instance && part.generation == id.generation).then_some(MotionId {
            instance: part.instance - u64::from(part.index),
            ..id
        })
    }
}

pub type RenderObject = crate::instance::Instance<SurfaceInstance>;

pub trait ObjectLighting {
    #[must_use]
    fn with_lightmap(self, placement: u32) -> Self;
    fn placement(&self) -> Option<u32>;
    fn shadow_source(&self) -> Option<(MeshHandle, Option<SkinPoseId>)>;
}

impl ObjectLighting for RenderObject {
    fn shadow_source(&self) -> Option<(MeshHandle, Option<SkinPoseId>)> {
        match self.surface.indirect_shadow_source {
            IndirectShadowSource::Mesh => Some((self.mesh, self.pose)),
            IndirectShadowSource::Disabled => None,
            IndirectShadowSource::Model { mesh, pose } => Some((mesh, pose)),
        }
    }
    /// Associate this mesh at its current transform with a stable baked placement.
    fn with_lightmap(mut self, placement: u32) -> Self {
        self.surface.lightmap = Some(StaticPlacement {
            id: placement,
            mesh: self.mesh,
            transform: self.transform,
        });
        self
    }
    fn placement(&self) -> Option<u32> {
        self.surface
            .lightmap
            .filter(|p| p.mesh == self.mesh && p.transform == self.transform && self.pose.is_none())
            .map(|p| p.id)
    }
}
