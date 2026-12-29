//! Per-instance controls for the standard material and lighting models.
use crate::{
    geometry::Transform,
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

#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceInstance {
    pub character: crate::material::CharacterControls,
    pub lightmap: Option<StaticPlacement>,
    pub indirect_shadow_source: IndirectShadowSource,
    /// Stable draw sharing this rigid instance's mesh and transform.
    /// Use for camera-clipped ranges of one object when the cut changes
    /// each frame. Every draw still needs its own unique motion id. The
    /// anchor must also point to itself. Posed meshes keep exact ranges.
    pub motion_anchor: Option<crate::instance::MotionId>,
    pub shadow_update: ShadowUpdate,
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
