//! Geometry, material selection and stable motion identity for extracted objects.
use crate::{
    material::MaterialHandle,
    mesh::{Mesh, MeshHandle, MeshIndexRange, MeshStreams, SkinPoseId},
    pbr::Transform,
};
use sashiko_renderer_core::graph::{Graph, GraphError};

/// Unique for each drawn object. Bump generation on respawn or teleport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MotionId {
    pub instance: u64,
    pub generation: u32,
}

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
/// Geometry and material selection, independent of any frame Graph or camera.
#[derive(Clone, Copy, Debug)]
pub struct RenderObject {
    /// Instance-local optical controls for skin and eyes. Other surfaces ignore these.
    pub character: crate::material::CharacterControls,
    pub mesh: MeshHandle,
    /// Stable, per-view identity for moving opaque or masked triangles.
    pub motion: Option<MotionId>,
    pub lightmap: Option<StaticPlacement>,
    pub material: MaterialHandle,
    /// Optional independent joint pose of this mesh.
    pub pose: Option<SkinPoseId>,
    /// Optional submesh in the shared index buffer.
    pub index_range: Option<MeshIndexRange>,
    pub transform: Transform,
    pub sort_center: Option<[f32; 3]>,
    pub tint: [f32; 4],
    /// Set false for a shadow-only mesh LOD in standard camera passes.
    pub camera_visible: bool,
    pub casts_shadow: bool,
    /// Defaults to this mesh's proxies, independently of direct-light shadow casting.
    pub indirect_shadow_source: IndirectShadowSource,
}
impl RenderObject {
    pub fn new(mesh: MeshHandle, material: MaterialHandle) -> Self {
        Self {
            character: Default::default(),
            mesh,
            motion: None,
            lightmap: None,
            material,
            pose: None,
            index_range: None,
            transform: Transform::IDENTITY,
            sort_center: None,
            camera_visible: true,
            casts_shadow: true,
            indirect_shadow_source: IndirectShadowSource::Mesh,
            tint: [1.; 4],
        }
    }
    #[must_use]
    pub fn with_motion(mut self, id: MotionId) -> Self {
        self.motion = Some(id);
        self
    }
    pub(crate) fn shadow_source(&self) -> Option<(MeshHandle, Option<SkinPoseId>)> {
        match self.indirect_shadow_source {
            IndirectShadowSource::Mesh => Some((self.mesh, self.pose)),
            IndirectShadowSource::Disabled => None,
            IndirectShadowSource::Model { mesh, pose } => Some((mesh, pose)),
        }
    }
    /// Associate this mesh at its current transform with a stable baked placement.
    #[must_use]
    pub fn with_lightmap(mut self, placement: u32) -> Self {
        self.lightmap = Some(StaticPlacement {
            id: placement,
            mesh: self.mesh,
            transform: self.transform,
        });
        self
    }
    pub(crate) fn placement(&self) -> Option<u32> {
        self.lightmap
            .filter(|p| p.mesh == self.mesh && p.transform == self.transform && self.pose.is_none())
            .map(|p| p.id)
    }
    /// Share a vertex/index allocation across several objects or material slots.
    /// Whole-mesh bounds conservatively bound the selected submesh.
    pub fn with_index_range(mut self, range: std::ops::Range<u32>) -> Result<Self, GraphError> {
        self.index_range = Some(MeshIndexRange::new(range)?);
        Ok(self)
    }

    /// Select the object's index range from the current mesh revision.
    /// A posed object needs the streams borrowed from the current view's geometry.
    pub fn import_mesh(
        &self,
        graph: &mut Graph,
        streams: MeshStreams<'_>,
    ) -> Result<Mesh, GraphError> {
        let posed = self
            .pose
            .map(|id| streams.pose_stream(graph, id, self.mesh))
            .transpose()?;
        self.select_range(streams.meshes().import_geometry(graph, self.mesh, posed)?)
    }

    pub(crate) fn select_range(&self, mut mesh: Mesh) -> Result<Mesh, GraphError> {
        if let Some(range) = self.index_range {
            let indices = range.indices();
            if indices.end > mesh.index_count {
                return Err(GraphError::invalid_input(
                    "submesh exceeds the drawable index buffer",
                ));
            }
            mesh.first_index = indices.start;
            mesh.index_count = indices.end - indices.start;
        }
        Ok(mesh)
    }

    #[must_use]
    pub fn with_transform(mut self, transform: Transform) -> Self {
        self.transform = transform;
        self
    }
}
