//! Registered, indexed mesh primitives for the view pipeline.
use crate::geometry::{Bounds, SurfaceVertex};
pub use sashiko_renderer_core::geometry::{MeshCapacity, MeshHandle};
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
    geometry::{GeometryData, MeshError, MeshRegistry},
    graph::{BufferDesc, BufferHandle, Graph, GraphError, ImportBuffer, ResourceKey},
    program::{ManagedRasterProgram, VertexAttribute},
};
use std::{collections::HashMap, sync::Arc};
use upload::UploadBatch;
mod meshlets;
mod skin;
pub mod unlit;
pub use meshlets::ShadowMeshlet;
pub use meshlets::ShadowPartition;
#[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
pub use skin::PoseSnapshot;
mod upload;
pub use skin::{ComputeSkinProgram, JointWeights, PreparedComputeSkin, SkinPoseId};
pub use skin::{FramePoses, PosedStream};
pub use upload::MeshCheckpoint;
pub use upload::MeshUploadProgress;

#[cfg(test)]
pub(crate) fn skinned_triangle() -> crate::PipelineResult<(Meshes, MeshHandle, [SurfaceVertex; 3])>
{
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
        .map(|p| SurfaceVertex::new(p, [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
    let joint = JointWeights {
        joints: [0; 4],
        weights: [1., 0., 0., 0.],
    };
    let mesh = meshes.create(MeshData::skinned_surface(
        &vertices,
        &[0, 1, 2],
        1,
        &[joint; 3],
    )?)?;
    Ok((meshes, mesh, vertices))
}

const VERTEX_BUFFER: &str = "mesh vertices";
const INDEX_BUFFER: &str = "mesh indices";

/// Registry and pose streams used to record geometry in a single graph.
/// A view supplies its shared pose cache. A standalone AS build uses its own.
#[derive(Clone, Copy)]
pub struct MeshStreams<'a> {
    pub(crate) meshes: &'a Meshes,
    pub(crate) poses: Option<&'a std::cell::RefCell<FramePoses>>,
}

impl<'a> MeshStreams<'a> {
    pub fn with_poses(self, poses: &'a std::cell::RefCell<FramePoses>) -> Self {
        Self {
            poses: Some(poses),
            ..self
        }
    }

    pub fn meshes(self) -> &'a Meshes {
        self.meshes
    }

    /// Resolve the graph-local vertices for the chosen pose, recording its
    /// deformation at most once per revision in this frame.
    pub fn pose_stream(
        &self,
        graph: &mut Graph,
        id: SkinPoseId,
        mesh: MeshHandle,
    ) -> Result<PosedStream, GraphError> {
        self.poses
            .ok_or_else(|| GraphError::invalid_input("record the scene's poses before drawing"))?
            .try_borrow_mut()
            .map_err(|_| GraphError::invalid_input("pose streams are already in use"))?
            .record(graph, self.meshes, id, mesh)
    }
}

/// A graph-local indexed mesh range. Vertex records must match the material's program.
#[derive(Clone, Copy, Debug)]
pub struct Mesh {
    /// Bounds of this indexed range in the same space as its vertices.
    pub bounds: Bounds,
    pub vertex_stride: u32,
    pub vertices: BufferHandle,
    pub indices: BufferHandle,
    pub first_index: u32,
    pub index_count: u32,
}

/// A nonempty triangle-list range starting at an index in the registered mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshIndexRange {
    first: u32,
    count: u32,
}

impl MeshIndexRange {
    pub fn new(range: std::ops::Range<u32>) -> Result<Self, GraphError> {
        let count = range
            .end
            .checked_sub(range.start)
            .filter(|count| *count > 0 && count.is_multiple_of(3))
            .ok_or_else(|| {
                GraphError::invalid_input("submesh must select one or more complete triangles")
            })?;
        Ok(Self {
            first: range.start,
            count,
        })
    }

    pub fn indices(self) -> std::ops::Range<u32> {
        self.first..self.first + self.count
    }
}

/// One indexed primitive and the vertex interpretation established at import.
pub struct MeshData {
    geometry: GeometryData,
    bounds: Bounds,
    shadow_meshlets: Option<Arc<[ShadowMeshlet]>>,
    shadow_proxies: Box<[crate::geometry::ShadowProxy]>,
    attributes: Vec<VertexAttribute>,
    skin: Option<Arc<skin::Skin>>,
}
impl MeshData {
    pub fn surface(vertices: &[SurfaceVertex], indices: &[u32]) -> Result<Self, GraphError> {
        // Encode whole records so the iterator has an exact size even on
        // large editable meshes. Keep the byte layout and endianness explicit.
        let records: Vec<_> = vertices.iter().map(|v| v.encode()).collect();
        let geometry = GeometryData::new(SurfaceVertex::STRIDE, records.as_flattened(), indices)?;
        Ok(Self::custom(
            geometry,
            indexed_bounds(indices, |i| vertices[i].position())?,
            SurfaceVertex::ATTRIBUTES,
        ))
    }
    /// Interleave the additional TEXCOORD_1 only on meshes whose material reads it.
    pub fn surface_uv1(
        vertices: &[SurfaceVertex],
        uv1: &[[f32; 2]],
        indices: &[u32],
    ) -> Result<Self, GraphError> {
        if vertices.len() != uv1.len() || !uv1.iter().flatten().copied().all(f32::is_finite) {
            return Err(GraphError::invalid_input(
                "material UV1 must provide a finite pair per vertex",
            ));
        }
        Self::encode_surface_uv1(vertices, uv1, indices)
    }
    // Both callers validate the entire input chart before packing.
    fn encode_surface_uv1(
        vertices: &[SurfaceVertex],
        uv1: &[[f32; 2]],
        indices: &[u32],
    ) -> Result<Self, GraphError> {
        let mut bytes = Vec::with_capacity(vertices.len() * SurfaceVertex::UV1_STRIDE as usize);
        for (v, [u, w]) in vertices.iter().zip(uv1) {
            bytes.extend_from_slice(&v.encode());
            bytes.extend_from_slice(&u.to_le_bytes());
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let geometry = GeometryData::new(SurfaceVertex::UV1_STRIDE, &bytes, indices)?;
        Ok(Self::custom(
            geometry,
            indexed_bounds(indices, |i| vertices[i].position())?,
            SurfaceVertex::UV1_ATTRIBUTES,
        ))
    }
    pub fn with_lightmap_uvs(mut self, uvs: &[[f32; 2]]) -> Result<Self, GraphError> {
        if uvs.iter().flatten().any(|v| !(0.0..=1.0).contains(v)) {
            return Err(GraphError::invalid_input(
                "lightmap UV outside the unit rectangle",
            ));
        }
        let bytes = uvs
            .iter()
            .flatten()
            .copied()
            .flat_map(f32::to_le_bytes)
            .collect();
        self.geometry = self.geometry.with_secondary_vertices(8, bytes)?;
        Ok(self)
    }
    pub fn unlit(vertices: &[unlit::Vertex], indices: &[u32]) -> Result<Self, GraphError> {
        let geometry = unlit::mesh_data(vertices, indices)?;
        Ok(Self::custom(
            geometry,
            indexed_bounds(indices, |i| vertices[i].position)?,
            ManagedRasterProgram::MESH_VERTEX_ATTRIBUTES,
        ))
    }
    pub fn custom(geometry: GeometryData, bounds: Bounds, attributes: &[VertexAttribute]) -> Self {
        Self {
            geometry,
            bounds,
            shadow_meshlets: None,
            shadow_proxies: Box::default(),
            attributes: attributes.to_vec(),
            skin: None,
        }
    }
}

fn indexed_bounds(
    indices: &[u32],
    point: impl Fn(usize) -> [f32; 3],
) -> Result<Bounds, GraphError> {
    // GeometryData has already checked that the index stream is nonempty and in range.
    let mut min = point(indices[0] as usize);
    let mut max = min;
    for &index in &indices[1..] {
        let p = point(index as usize);
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    Bounds::new(min, max)
}
struct Layout {
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    ray_vertices: Option<u32>,
    shadow_envelope: Option<crate::geometry::ShadowCapsule>,
    position_at_start: bool,
    skin: Option<Arc<skin::Skin>>,
    bounds: Bounds,
    shadow_proxies: Arc<[crate::geometry::ShadowProxy]>,
    shadow_meshlets: Option<Arc<[ShadowMeshlet]>>,
    attributes: Vec<VertexAttribute>,
    vertex_stride: u32,
    index_count: u32,
}
impl MeshData {
    fn into_parts(self) -> (GeometryData, Arc<Layout>) {
        let layout = Layout {
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            ray_vertices: {
                let stride = self.geometry.vertex_stride() as usize;
                (stride >= 12
                    && stride.is_multiple_of(4)
                    && self.geometry.vertex_bytes().chunks_exact(stride).all(|v| {
                        v[..12]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|b| f32::from_le_bytes(*b).is_finite())
                    }))
                .then(|| u32::try_from(self.geometry.vertex_count()).ok())
                .flatten()
            },
            position_at_start: self.attributes.iter().any(|a| {
                a.location == 0
                    && a.offset == 0
                    && a.format == sashiko_renderer_core::program::VertexFormat::Float32x3
            }),
            skin: self.skin,
            bounds: self.bounds,
            shadow_envelope: crate::geometry::ShadowCapsule::envelope(
                self.shadow_proxies.iter().map(|p| p.capsule),
            ),
            shadow_proxies: self.shadow_proxies.into(),
            attributes: self.attributes,
            vertex_stride: self.geometry.vertex_stride(),
            index_count: self
                .shadow_meshlets
                .as_ref()
                .map_or(self.geometry.index_count(), |m| m[0].first_index),
            shadow_meshlets: self.shadow_meshlets,
        };
        (self.geometry, Arc::new(layout))
    }
}
struct Resident {
    layout: Arc<Layout>,
    revision: u64,
    uploaded_by: sashiko_renderer_core::runtime::FrameId,
    buffers: [Option<ImportBuffer>; 4],
}
#[derive(Default)]
struct Upload {
    keys: [Option<ResourceKey>; 4],
    accepted_bytes: u64,
}
// Published layout ownership moves here until explicit GPU collection. Import
// tokens return their range slots at publication; only their registrations remain.
struct RetiredVersion {
    keys: [Option<ResourceKey>; 4],
    _layout: Option<Arc<Layout>>,
}

struct Asset {
    selected_epoch: u64,
    layout: Arc<Layout>,
    revision: u64,
    active: Option<Resident>,
    upload: Upload,
}
impl Asset {
    fn drawable_layout(&self) -> &Layout {
        self.active
            .as_ref()
            .map_or(&self.layout, |ready| &ready.layout)
    }

    fn retire_upload(&mut self, retired: &mut Vec<RetiredVersion>) {
        let keys = std::mem::take(&mut self.upload).keys;
        if keys.iter().any(Option::is_some) {
            retired.push(RetiredVersion {
                keys,
                _layout: None,
            });
        }
    }
    fn retire_active(&mut self, retired: &mut Vec<RetiredVersion>) {
        if let Some(active) = self.active.take() {
            retired.push(RetiredVersion {
                keys: active.buffers.map(|buffer| buffer.map(|b| b.key())),
                _layout: Some(active.layout),
            });
        }
    }
}

/// Owns mesh identities, CPU geometry and GPU registrations for one runtime.
pub struct Meshes {
    #[cfg(feature = "memory-profiling")]
    recorded_pose_bytes: std::sync::atomic::AtomicU64,
    poses: HashMap<SkinPoseId, skin::Pose>,
    // Stable across moves. Drivers only keep weak keys, never the meshes.
    pose_key: Option<Arc<()>>,
    registry: MeshRegistry,
    assets: HashMap<MeshHandle, Asset>,
    retired: Vec<RetiredVersion>,
    batch: UploadBatch,
}
impl Meshes {
    /// Use the mesh registry without a raster view's pose cache.
    pub fn streams(&self) -> MeshStreams<'_> {
        MeshStreams {
            meshes: self,
            poses: None,
        }
    }

    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    pub fn ray_layout(
        &self,
        mesh: MeshHandle,
        deformable: bool,
    ) -> Result<crate::core::acceleration::TriangleLayout, GraphError> {
        let asset = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown ray mesh"))?;
        let l = asset.drawable_layout();
        if !l.position_at_start || (deformable && l.skin.is_none()) {
            return Err(GraphError::invalid_input(
                "expected indexed mesh with position at offset zero",
            ));
        }
        Ok(crate::core::acceleration::TriangleLayout {
            vertices: l
                .ray_vertices
                .ok_or_else(|| GraphError::invalid_input("invalid AS vertex data"))?,
            triangles: l.index_count / 3,
            stride: l.vertex_stride,
            deformable,
        })
    }
    /// Length of the staged mesh's main index stream. Extra shadow ranges
    /// in the upload buffer are never selectable camera triangles.
    pub fn source_index_count(&self, mesh: MeshHandle) -> Result<u32, GraphError> {
        self.assets
            .get(&mesh)
            .map(|asset| asset.layout.index_count)
            .ok_or_else(|| GraphError::invalid_input("unknown mesh"))
    }
    /// Local bounds of the staged, unskinned mesh, before any instance transform.
    pub fn source_bounds(&self, mesh: MeshHandle) -> Result<Bounds, GraphError> {
        self.assets
            .get(&mesh)
            .map(|asset| asset.layout.bounds)
            .ok_or_else(|| GraphError::invalid_input("unknown mesh"))
    }
    /// Borrow the current source at an asset or authoring boundary. This is
    /// the unskinned mesh and may differ from an older in-flight GPU version.
    /// Use [`Self::source_index_count`] for the main range of the index buffer.
    pub fn geometry(&self, mesh: MeshHandle) -> Result<&GeometryData, GraphError> {
        self.registry
            .geometry(mesh)
            .map_err(|e| GraphError::invalid_input(e.to_string()))
    }

    /// Budget the two initialized imports for each distinct mesh referenced by
    /// this frame. Register their resident physical classes with [`Self::reserve`].
    pub fn reserve_imports(
        preparation: &mut Preparation,
        max_meshes: usize,
    ) -> Result<(), GraphError> {
        preparation.add_graph_requirements(
            GraphRequirements::imports(VERTEX_BUFFER, max_meshes, 1)?
                .checked_add(GraphRequirements::imports(INDEX_BUFFER, max_meshes, 1)?)?,
        )
    }
    pub fn new(capacity: MeshCapacity) -> Result<Self, MeshError> {
        let registry = MeshRegistry::new(capacity)?;
        // Between collections each live slot starts with at most a published
        // and an uploading version. Each accepted update/removal retires at
        // most two more. release_gpu drains the queue before detaching assets.
        let retired_capacity = capacity
            .meshes
            .checked_add(capacity.retired_mesh_versions)
            .and_then(|versions| versions.checked_mul(2))
            .ok_or_else(|| MeshError::capacity_exhausted("mesh retirement capacity overflow"))?;
        let mut retired = Vec::new();
        retired.try_reserve_exact(retired_capacity).map_err(|_| {
            MeshError::capacity_exhausted("unable to reserve mesh retirement queue")
        })?;
        let mut assets = HashMap::new();
        assets
            .try_reserve(capacity.meshes)
            .map_err(|_| MeshError::capacity_exhausted("unable to reserve mesh assets"))?;
        Ok(Self {
            #[cfg(feature = "memory-profiling")]
            recorded_pose_bytes: 0.into(),
            poses: HashMap::new(),
            pose_key: None,
            registry,
            assets,
            retired,
            batch: UploadBatch::new(capacity.meshes)?,
        })
    }
    pub fn create(&mut self, data: MeshData) -> Result<MeshHandle, MeshError> {
        let (geometry, layout) = data.into_parts();
        let handle = self.registry.create_mesh(geometry)?;
        self.assets.insert(
            handle,
            Asset {
                selected_epoch: 0,
                layout,
                revision: 1,
                active: None,
                upload: Upload::default(),
            },
        );
        Ok(handle)
    }
    /// Stage new geometry. The current drawable version remains available until
    /// the complete replacement is accepted by the GPU queue.
    pub fn update(&mut self, mesh: MeshHandle, data: MeshData) -> Result<(), MeshError> {
        let (geometry, layout) = data.into_parts();
        self.registry.update_mesh(mesh, geometry)?;
        let asset = self.assets.get_mut(&mesh).expect("registered mesh");
        asset.retire_upload(&mut self.retired);
        asset.layout = layout;
        asset.revision = self.registry.mesh_revision(mesh).expect("registered mesh");
        Ok(())
    }
    pub fn remove(&mut self, mesh: MeshHandle) -> Result<(), MeshError> {
        self.registry.delete_mesh(mesh)?;
        self.poses.retain(|_, pose| pose.mesh != mesh);
        let mut asset = self.assets.remove(&mesh).expect("registered mesh");
        asset.retire_upload(&mut self.retired);
        asset.retire_active(&mut self.retired);
        Ok(())
    }

    pub fn source_revision(&self, mesh: MeshHandle) -> Result<u64, MeshError> {
        self.registry.mesh_revision(mesh)
    }

    pub fn resident_revision(&self, mesh: MeshHandle) -> Option<u64> {
        Some(self.assets.get(&mesh)?.active.as_ref()?.revision)
    }

    pub fn resident_submission(
        &self,
        mesh: MeshHandle,
    ) -> Option<sashiko_renderer_core::runtime::FrameId> {
        Some(self.assets.get(&mesh)?.active.as_ref()?.uploaded_by)
    }

    pub fn retirement_usage(&self) -> (usize, usize) {
        self.registry.retirement_usage()
    }
    /// Register resident buffer classes once. Budget overlapping versions at updates.
    pub fn reserve(&self, preparation: &mut Preparation) -> Result<(), GraphError> {
        self.reserve_selection(preparation, self.registry.live_mesh_handles())
    }

    pub fn reserve_selection(
        &self,
        preparation: &mut Preparation,
        handles: impl Iterator<Item = MeshHandle>,
    ) -> Result<(), GraphError> {
        let mut classes = Vec::new();
        let mut upload = GraphRequirements::default();
        for handle in handles {
            let data = self.geometry(handle)?;
            let uv = usize::from(data.secondary_byte_len() > 0);
            let storage = usize::from(data.storage_byte_len() > 0);
            let extra = uv + storage;
            upload = upload.checked_add(GraphRequirements {
                resources: 2 + extra,
                // Each resident stream has one contiguous initialized range
                // when the frame imports it after the mesh upload completes.
                initial_ranges: 2 + extra,
                passes: 2 + extra,
                accesses: 2 + extra,
                name_bytes: "mesh verticesmesh indicesmesh vertex uploadmesh index upload".len()
                    + uv * "mesh UVmesh UV upload".len()
                    + storage * "skin bindskin bind upload".len(),
                ..Default::default()
            })?;
            for size in [
                data.vertex_byte_len(),
                data.index_byte_len(),
                data.secondary_byte_len(),
                data.storage_byte_len(),
            ]
            .into_iter()
            .filter(|&s| s > 0)
            {
                classes.push(ResourceClass::Buffer {
                    desc: BufferDesc { size },
                    count: 1,
                });
            }
        }
        preparation.add_requirements(
            upload,
            WorkingSet {
                resources: &classes,
                ..Default::default()
            },
        )
    }
    pub fn revision(&self, mesh: MeshHandle) -> Result<u64, GraphError> {
        let asset = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown mesh handle"))?;
        Ok(asset
            .active
            .as_ref()
            .map_or(asset.revision, |ready| ready.revision))
    }
    /// Reserve a spare vertex/index pair for staging a replacement of the given
    /// sizes while previous draws continue to reference the published version.
    pub fn reserve_replacement(
        &self,
        mesh: MeshHandle,
        preparation: &mut Preparation,
    ) -> Result<(), GraphError> {
        let data = self
            .registry
            .geometry(mesh)
            .map_err(|e| GraphError::invalid_input(e.to_string()))?;
        for size in [data.secondary_byte_len(), data.storage_byte_len()]
            .into_iter()
            .filter(|&size| size > 0)
        {
            preparation.reserve_buffer(BufferDesc { size }, 1)?;
        }
        preparation.add_working_set(WorkingSet {
            resources: &[
                ResourceClass::Buffer {
                    desc: BufferDesc {
                        size: data.vertex_byte_len(),
                    },
                    count: 1,
                },
                ResourceClass::Buffer {
                    desc: BufferDesc {
                        size: data.index_byte_len(),
                    },
                    count: 1,
                },
            ],
            ..Default::default()
        })
    }
    pub fn position_stride(&self, mesh: MeshHandle) -> Result<u32, GraphError> {
        let layout = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown mesh"))?
            .drawable_layout();
        if !layout.position_at_start {
            return Err(GraphError::invalid_input(
                "picking requires a float3 position at location and offset zero",
            ));
        }
        Ok(layout.vertex_stride)
    }

    /// Check a mesh/program pairing when building or updating the scene.
    pub fn check_layout(
        &self,
        mesh: MeshHandle,
        program: &ManagedRasterProgram,
    ) -> Result<(), GraphError> {
        self.check_vertex_layout(
            mesh,
            program.descriptor().vertex_attributes,
            program.vertex_stride(),
        )
    }

    pub fn check_vertex_layout(
        &self,
        mesh: MeshHandle,
        attributes: &[VertexAttribute],
        stride: u32,
    ) -> Result<(), GraphError> {
        let asset = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown mesh handle"))?;
        let layout = asset.drawable_layout();
        if layout.attributes != attributes || layout.vertex_stride != stride {
            return Err(GraphError::invalid_input(
                "mesh vertex layout differs from material",
            ));
        }
        Ok(())
    }

    /// Import a mesh's resident secondary stream for lightmap feedback.
    /// The caller uses this alongside the same mesh's vertex/index range.
    pub fn import_lightmap_uvs(
        &self,
        graph: &mut Graph,
        mesh: MeshHandle,
    ) -> Result<sashiko_renderer_core::graph::BufferHandle, GraphError> {
        let stream = self
            .assets
            .get(&mesh)
            .and_then(|a| a.active.as_ref())
            .and_then(|a| a.buffers[2].as_ref())
            .ok_or_else(|| {
                GraphError::invalid_input(
                    "static placement requires a resident mesh with lightmap UVs",
                )
            })?;
        graph.import_readonly_buffer("mesh UV", stream)
    }
    /// Import the current resident vertex/index range into this Graph.
    pub fn import(&self, graph: &mut Graph, mesh: MeshHandle) -> Result<Mesh, GraphError> {
        self.import_geometry(graph, mesh, None)
    }

    pub(crate) fn import_geometry(
        &self,
        graph: &mut Graph,
        mesh: MeshHandle,
        posed: Option<skin::PosedStream>,
    ) -> Result<Mesh, GraphError> {
        let asset = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown mesh handle"))?;
        let active = asset
            .active
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("prepare the mesh before drawing"))?;
        let (vertices, bounds) = match posed {
            Some(stream) => (stream.vertices, stream.bounds),
            None => (
                graph.import_readonly_buffer(VERTEX_BUFFER, active.buffers[0].as_ref().unwrap())?,
                active.layout.bounds,
            ),
        };
        Ok(Mesh {
            bounds,
            vertex_stride: active.layout.vertex_stride,
            vertices,
            indices: graph
                .import_readonly_buffer(INDEX_BUFFER, active.buffers[1].as_ref().unwrap())?,
            first_index: 0,
            index_count: active.layout.index_count,
        })
    }
}
