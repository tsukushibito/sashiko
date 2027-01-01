//! Linear blend skinning from the final mesh-space joint palette supplied by the host.
use super::*;
mod bounds;
mod compute;
use crate::geometry::Transform;
use bounds::JointBounds;
pub use compute::{ComputeSkinProgram, PreparedComputeSkin};
use sashiko_renderer_core::graph::{BufferHandle, GraphCapacityKind};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

const STREAM: &str = "posed vertices";
const UPLOAD: &str = "upload posed vertices";

#[derive(Clone, Copy)]
pub struct JointWeights {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

pub(super) struct Skin {
    compute: Option<(PreparedComputeSkin, JointBounds)>,
    joints: usize,
    vertices: Vec<(SurfaceVertex, JointWeights)>,
    uv1: Box<[[f32; 2]]>,
}

impl MeshData {
    /// Attach reusable mesh-space shadow shapes. Joint indices refer to this mesh's
    /// final skinning palette. A rigid proxy follows only the instance transform.
    pub fn with_shadow_proxies(
        mut self,
        proxies: Vec<crate::geometry::ShadowProxy>,
    ) -> Result<Self, GraphError> {
        let joints = self.skin.as_ref().map_or(0, |skin| skin.joints);
        if proxies
            .iter()
            .filter_map(|proxy| proxy.joint)
            .any(|j| usize::from(j) >= joints)
        {
            return Err(GraphError::invalid_input("invalid shadow proxy joint"));
        }
        self.shadow_proxies = proxies.into_boxed_slice();
        Ok(self)
    }

    /// Bind positions and weights share vertex order. The host supplies its
    /// final joint matrices (including inverse bind transforms) at pose update.
    pub fn skinned_surface(
        vertices: &[SurfaceVertex],
        indices: &[u32],
        joint_count: usize,
        influences: &[JointWeights],
    ) -> Result<Self, GraphError> {
        Self::surface(vertices, indices)?.attach_skin(vertices, &[], joint_count, influences)
    }

    /// Carry TEXCOORD_1 unchanged after the ordinary posed surface attributes.
    pub fn skinned_surface_uv1(
        vertices: &[SurfaceVertex],
        uv1: &[[f32; 2]],
        indices: &[u32],
        joint_count: usize,
        influences: &[JointWeights],
    ) -> Result<Self, GraphError> {
        Self::surface_uv1(vertices, uv1, indices)?.attach_skin(
            vertices,
            uv1,
            joint_count,
            influences,
        )
    }

    fn attach_skin(
        mut self,
        vertices: &[SurfaceVertex],
        uv1: &[[f32; 2]],
        joint_count: usize,
        influences: &[JointWeights],
    ) -> Result<Self, GraphError> {
        if influences.len() != vertices.len() || !(1..=65536).contains(&joint_count) {
            return Err(GraphError::invalid_input(
                "incompatible skin joint or vertex count",
            ));
        }
        let mut weighted = Vec::with_capacity(vertices.len());
        for (&vertex, &influence) in vertices.iter().zip(influences) {
            let total = influence.weights.into_iter().map(f64::from).sum::<f64>();
            if !total.is_finite()
                || total <= 0.
                || influence
                    .weights
                    .iter()
                    .zip(influence.joints)
                    .any(|(&w, j)| w < 0. || (w > 0. && usize::from(j) >= joint_count))
            {
                return Err(GraphError::invalid_input(
                    "invalid skin joint indices or weights",
                ));
            }
            let weights = influence.weights.map(|w| (f64::from(w) / total) as f32);
            weighted.push((
                vertex,
                JointWeights {
                    weights,
                    ..influence
                },
            ));
        }
        self.skin = Some(Arc::new(Skin {
            uv1: uv1.into(),
            compute: None,
            joints: joint_count,
            vertices: weighted,
        }));
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq)]
pub struct SkinPoseId(u64);

pub(super) struct Pose {
    pub(super) mesh: MeshHandle,
    skin: Arc<Skin>,
    revision: u64,
    bounds: Bounds,
    shadow_proxies: Arc<[crate::geometry::ShadowProxy]>,
    shadow_envelope: Option<crate::geometry::ShadowCapsule>,
    posed_capsules: Vec<crate::geometry::ShadowCapsule>,
    shadow_scratch: Vec<crate::geometry::ShadowCapsule>,
    data: PoseData,
}

enum PoseData {
    Cpu { bytes: Vec<u8>, scratch: Vec<u8> },
    Compute(Vec<Transform>),
}

fn deform<const STRIDE: usize>(
    vertices: &[(SurfaceVertex, JointWeights)],
    palette: &[Transform],
    scratch: &mut [u8],
) -> Result<Bounds, GraphError> {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for ((vertex, influence), dst) in vertices.iter().zip(scratch.as_chunks_mut::<STRIDE>().0) {
        let joints = influence
            .joints
            .into_iter()
            .zip(influence.weights)
            .filter(|(_, w)| *w > 0.)
            .map(|(i, w)| (palette[usize::from(i)], w));
        let result = vertex.skinned(joints)?;
        for ((min, max), v) in low.iter_mut().zip(&mut high).zip(result.position()) {
            *min = min.min(v);
            *max = max.max(v);
        }
        dst[..SurfaceVertex::STRIDE as usize].copy_from_slice(&result.encode());
    }
    Bounds::new(low, high)
}

impl Meshes {
    /// Bytes of posed vertex or palette uploads recorded since the previous observation.
    #[cfg(feature = "memory-profiling")]
    pub fn take_recorded_pose_bytes(&self) -> u64 {
        self.recorded_pose_bytes.swap(0, Ordering::Relaxed)
    }
    pub fn pose_count(&self) -> usize {
        self.poses.len()
    }

    /// Allocate one independently animated instance of a registered skin at load time.
    pub fn create_pose(&mut self, mesh: MeshHandle) -> Result<SkinPoseId, GraphError> {
        let layout = &self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown skin mesh"))?
            .layout;
        let skin = layout
            .skin
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("mesh has no skin"))?;
        let (data, bounds) = if let Some((_, ranges)) = &skin.compute {
            let palette = vec![Transform::IDENTITY; skin.joints];
            let bounds = ranges.transform(&palette)?;
            (PoseData::Compute(palette), bounds)
        } else {
            // Seed both sides of the ring once. Deformation only overwrites
            // the surface prefix, leaving the second chart untouched.
            let mut bytes = Vec::with_capacity(skin.vertices.len() * layout.vertex_stride as usize);
            for (i, (vertex, _)) in skin.vertices.iter().enumerate() {
                bytes.extend(vertex.encode());
                if let Some(uv) = skin.uv1.get(i) {
                    bytes.extend_from_slice(uv.map(f32::to_le_bytes).as_flattened());
                }
            }
            (
                PoseData::Cpu {
                    scratch: bytes.clone(),
                    bytes,
                },
                layout.bounds,
            )
        };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = SkinPoseId(
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .expect("skin pose IDs exhausted"),
        );
        self.pose_key.get_or_insert_with(|| Arc::new(()));
        self.poses.insert(
            id,
            Pose {
                mesh,
                shadow_proxies: Arc::clone(&layout.shadow_proxies),
                shadow_envelope: layout.shadow_envelope,
                posed_capsules: Vec::with_capacity(layout.shadow_proxies.len()),
                shadow_scratch: Vec::with_capacity(layout.shadow_proxies.len()),
                skin: Arc::clone(skin),
                revision: 1,
                bounds,
                data,
            },
        );
        Ok(id)
    }

    /// Exact history allocation, including compute dispatch padding.
    pub fn pose_buffer(&self, id: SkinPoseId) -> Result<BufferDesc, GraphError> {
        let pose = self
            .poses
            .get(&id)
            .ok_or_else(|| GraphError::invalid_input("unknown skin pose"))?;
        Ok(match &pose.data {
            PoseData::Cpu { bytes, .. } => BufferDesc {
                size: bytes.len() as u64,
            },
            PoseData::Compute(_) => pose
                .skin
                .compute
                .as_ref()
                .expect("compute pose")
                .0
                .output_desc(),
        })
    }

    pub fn remove_pose(&mut self, id: SkinPoseId) -> bool {
        self.poses.remove(&id).is_some()
    }

    /// Deform a pose once for all views, submeshes and shadow passes. Failed
    /// updates leave the previous vertex stream and its bounds available.
    pub fn set_joint_transforms(
        &mut self,
        id: SkinPoseId,
        palette: &[Transform],
    ) -> Result<(), GraphError> {
        let pose = self
            .poses
            .get_mut(&id)
            .ok_or_else(|| GraphError::invalid_input("unknown skin pose"))?;
        if palette.len() != pose.skin.joints {
            return Err(GraphError::invalid_input(
                "joint palette size differs from the skin",
            ));
        }
        pose.shadow_scratch.clear();
        for proxy in pose.shadow_proxies.iter() {
            let capsule = match proxy.joint {
                Some(joint) => proxy.capsule.transformed(palette[usize::from(joint)])?,
                None => proxy.capsule,
            };
            pose.shadow_scratch.push(capsule);
        }
        match &mut pose.data {
            PoseData::Compute(stored) => {
                let (_, bounds) = pose.skin.compute.as_ref().expect("compute pose");
                pose.bounds = bounds.transform(palette)?;
                stored.copy_from_slice(palette);
            }
            PoseData::Cpu { bytes, scratch } => {
                pose.bounds = if pose.skin.uv1.is_empty() {
                    deform::<{ SurfaceVertex::STRIDE as usize }>(
                        &pose.skin.vertices,
                        palette,
                        scratch,
                    )?
                } else {
                    deform::<{ SurfaceVertex::UV1_STRIDE as usize }>(
                        &pose.skin.vertices,
                        palette,
                        scratch,
                    )?
                };
                std::mem::swap(scratch, bytes);
            }
        }
        if !pose.shadow_scratch.is_empty() {
            std::mem::swap(&mut pose.shadow_scratch, &mut pose.posed_capsules);
            pose.shadow_envelope =
                crate::geometry::ShadowCapsule::envelope(pose.posed_capsules.iter().copied());
        }
        pose.revision = pose
            .revision
            .checked_add(1)
            .expect("pose revisions exhausted");
        Ok(())
    }

    fn pose(&self, id: SkinPoseId, mesh: MeshHandle, layout: &Layout) -> Result<&Pose, GraphError> {
        let pose = self
            .poses
            .get(&id)
            .ok_or_else(|| GraphError::invalid_input("unknown skin pose"))?;
        if pose.mesh != mesh
            || !layout
                .skin
                .as_ref()
                .is_some_and(|skin| Arc::ptr_eq(skin, &pose.skin))
        {
            return Err(GraphError::invalid_input(
                "pose belongs to a different mesh or skin revision",
            ));
        }
        Ok(pose)
    }

    /// After import_mesh has validated this pose for the recorded draw.
    pub fn cpu_pose_bytes(&self, id: SkinPoseId) -> Option<&[u8]> {
        match &self.poses.get(&id)?.data {
            PoseData::Cpu { bytes, .. } => Some(bytes),
            PoseData::Compute(_) => None,
        }
    }

    pub fn shadow_count(&self, mesh: MeshHandle) -> Result<usize, GraphError> {
        let asset = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown shadow proxy mesh"))?;
        Ok(asset
            .layout
            .shadow_proxies
            .len()
            .max(asset.drawable_layout().shadow_proxies.len()))
    }

    pub fn collect_shadows(
        &self,
        source: (MeshHandle, Option<SkinPoseId>),
        transform: Transform,
        visible: impl FnOnce(crate::geometry::ShadowCapsule) -> bool,
        out: &mut Vec<crate::geometry::ShadowCapsule>,
    ) -> Result<(), GraphError> {
        let (mesh, id) = source;
        let layout = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown shadow proxy mesh"))?
            .drawable_layout();
        if layout.shadow_proxies.is_empty() {
            return Ok(());
        }
        let pose = id.map(|id| self.pose(id, mesh, layout)).transpose()?;
        if let Some(pose) = pose
            && !Arc::ptr_eq(&pose.shadow_proxies, &layout.shadow_proxies)
        {
            return Err(GraphError::invalid_input(
                "pose belongs to a different shadow proxy revision",
            ));
        }
        let envelope = pose.map_or(layout.shadow_envelope, |pose| pose.shadow_envelope);
        if envelope
            .and_then(|bounds| bounds.transformed(transform).ok())
            .is_some_and(|bounds| !visible(bounds))
        {
            return Ok(());
        }
        if layout.shadow_proxies.len() > out.capacity() - out.len() {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::InputRecords("indirect shadow proxies"),
                out.capacity(),
                out.len().checked_add(layout.shadow_proxies.len()),
            ));
        }
        if let Some(pose) = pose
            && !pose.posed_capsules.is_empty()
        {
            for capsule in &pose.posed_capsules {
                out.push(capsule.transformed(transform)?);
            }
        } else {
            for proxy in layout.shadow_proxies.iter() {
                out.push(proxy.capsule.transformed(transform)?);
            }
        }
        Ok(())
    }

    pub fn pose_metadata(
        &self,
        id: SkinPoseId,
        mesh: MeshHandle,
    ) -> Result<(Bounds, u64), GraphError> {
        let asset = self
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown skin mesh"))?;
        let pose = self.pose(id, mesh, asset.drawable_layout())?;
        Ok((pose.bounds, pose.revision))
    }

    pub fn reserve_poses(
        &self,
        prep: &mut Preparation,
        poses: impl IntoIterator<Item = (MeshHandle, SkinPoseId)>,
    ) -> Result<(), GraphError> {
        let mut seen = HashSet::new();
        for (mesh, id) in poses {
            let asset = self
                .assets
                .get(&mesh)
                .ok_or_else(|| GraphError::invalid_input("unknown skin mesh"))?;
            let pose = self.pose(id, mesh, &asset.layout)?;
            if !seen.insert(id) {
                continue;
            }
            if let Some((prepared, _)) = &pose.skin.compute {
                prepared.reserve_pose(prep)?;
                prep.add_graph_requirements(GraphRequirements {
                    resources: 1,
                    name_bytes: "skin bind".len(),
                    ..Default::default()
                })?;
            } else if let PoseData::Cpu { bytes, .. } = &pose.data {
                prep.reserve_buffer(
                    BufferDesc {
                        size: bytes.len() as u64,
                    },
                    1,
                )?;
                prep.add_graph_requirements(GraphRequirements {
                    resources: 1,
                    passes: 1,
                    accesses: 1,
                    name_bytes: STREAM.len() + UPLOAD.len(),
                    upload_bytes: bytes.len(),
                    ..Default::default()
                })?;
            }
        }
        Ok(())
    }
}

/// One preallocated sample for a BLAS built ahead of its TLAS. The owning
/// scene entry associates the sample with exactly one mesh and pose.
pub struct PoseSnapshot {
    id: SkinPoseId,
    revision: u64,
    bounds: Bounds,
    data: PoseData,
}

#[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
impl PoseSnapshot {
    pub fn prepare(meshes: &Meshes, id: SkinPoseId, mesh: MeshHandle) -> Result<Self, GraphError> {
        let pose = meshes
            .poses
            .get(&id)
            .filter(|p| p.mesh == mesh)
            .ok_or_else(|| GraphError::invalid_input("invalid AS skin pose"))?;
        let data = match &pose.data {
            PoseData::Compute(palette) => {
                PoseData::Compute(vec![Transform::IDENTITY; palette.len()])
            }
            PoseData::Cpu { bytes, .. } => PoseData::Cpu {
                bytes: vec![0; bytes.len()],
                scratch: Vec::new(),
            },
        };
        Ok(Self {
            id,
            revision: 0,
            bounds: pose.bounds,
            data,
        })
    }
    pub fn capture(&mut self, meshes: &Meshes) -> Result<(), GraphError> {
        // Pose IDs are globally unique. A live pose never changes storage shape.
        let pose = meshes
            .poses
            .get(&self.id)
            .ok_or_else(|| GraphError::invalid_input("snapshot pose no longer registered"))?;
        match (&mut self.data, &pose.data) {
            (PoseData::Compute(dst), PoseData::Compute(src)) => dst.copy_from_slice(src),
            (PoseData::Cpu { bytes: dst, .. }, PoseData::Cpu { bytes: src, .. }) => {
                dst.copy_from_slice(src)
            }
            _ => unreachable!("pose format changed"),
        }
        self.revision = pose.revision;
        self.bounds = pose.bounds;
        Ok(())
    }

    /// Import the captured pose into a fresh graph, even if the live pose moved.
    pub fn import(
        &self,
        graph: &mut Graph,
        poses: &mut FramePoses,
        meshes: &Meshes,
        mesh: MeshHandle,
    ) -> Result<Mesh, GraphError> {
        let posed = poses.record_sample(graph, meshes, self.id, mesh, Some(self))?;
        meshes.import_geometry(graph, mesh, Some(posed))
    }
}

#[derive(Default)]
/// Graph-local posed vertices. Reserve once during preparation. Call begin
/// once per Graph before sharing this cache across independently typed scenes.
pub struct FramePoses {
    streams: HashMap<SkinPoseId, PosedStream>,
    sources: Vec<(std::sync::Weak<()>, usize)>,
    graph: u64,
}
#[derive(Clone, Copy)]
pub struct PosedStream {
    mesh: MeshHandle,
    pub(crate) revision: u64,
    pub(crate) vertices: BufferHandle,
    pub(super) bounds: Bounds,
}
impl PosedStream {
    pub fn vertices(self) -> BufferHandle {
        self.vertices
    }
    pub fn revision(self) -> u64 {
        self.revision
    }
}
impl FramePoses {
    /// Reuse the scene's pose cache when available, falling back to this cache
    /// for standalone recording. A stream cannot be paired with a different mesh.
    pub fn import(
        &mut self,
        graph: &mut Graph,
        streams: MeshStreams<'_>,
        mesh: MeshHandle,
        pose: Option<SkinPoseId>,
    ) -> Result<Mesh, GraphError> {
        let stream = match pose {
            Some(id) if streams.poses.is_some() => Some(streams.pose_stream(graph, id, mesh)?),
            Some(id) => Some(self.record(graph, streams.meshes, id, mesh)?),
            None => None,
        };
        streams.meshes.import_geometry(graph, mesh, stream)
    }

    pub fn reserve(&mut self, poses: usize) {
        self.streams.clear();
        self.streams.reserve(poses);
    }

    pub(crate) fn try_reserve(&mut self, poses: usize) -> Result<(), GraphError> {
        self.streams.clear();
        self.streams.try_reserve(poses).map_err(|_| {
            GraphError::capacity_error(
                GraphCapacityKind::Resources,
                self.streams.capacity(),
                Some(poses),
            )
        })
    }

    // Multiple views can use the same registry or disjoint registries in a
    // single Graph. Refresh a registry's count only at preparation boundaries.
    pub(crate) fn prepare_source(&mut self, meshes: &Meshes) -> Result<(), GraphError> {
        self.sources.retain(|(key, _)| key.strong_count() != 0);
        let Some(key) = &meshes.pose_key else {
            return Ok(());
        };
        let count = meshes.pose_count();
        let mut total = count;
        let mut current = None;
        for (i, (other, n)) in self.sources.iter().enumerate() {
            if other.as_ptr() == Arc::as_ptr(key) {
                current = Some(i);
            } else {
                total = total.checked_add(*n).ok_or_else(|| {
                    GraphError::capacity_error(
                        GraphCapacityKind::Resources,
                        self.streams.capacity(),
                        None,
                    )
                })?;
            }
        }
        // Publish the new count only after both reservations have succeeded.
        self.try_reserve(total)?;
        if let Some(i) = current {
            self.sources[i].1 = count;
        } else if count != 0 {
            self.sources.try_reserve(1).map_err(|_| {
                GraphError::capacity_error(
                    GraphCapacityKind::Resources,
                    self.sources.capacity(),
                    Some(self.sources.len() + 1),
                )
            })?;
            self.sources.push((Arc::downgrade(key), count));
        }
        Ok(())
    }

    pub fn begin(&mut self, graph: u64) {
        self.graph = graph;
        self.streams.clear();
    }

    pub(crate) fn record(
        &mut self,
        graph: &mut Graph,
        meshes: &Meshes,
        id: SkinPoseId,
        mesh: MeshHandle,
    ) -> Result<PosedStream, GraphError> {
        self.record_sample(graph, meshes, id, mesh, None)
    }

    pub(crate) fn record_sample(
        &mut self,
        graph: &mut Graph,
        meshes: &Meshes,
        id: SkinPoseId,
        mesh: MeshHandle,
        snapshot: Option<&PoseSnapshot>,
    ) -> Result<PosedStream, GraphError> {
        if self.graph != graph.graph_id() {
            return Err(GraphError::invalid_input(
                "pose requested outside the current frame graph",
            ));
        }
        let asset = meshes
            .assets
            .get(&mesh)
            .ok_or_else(|| GraphError::invalid_input("unknown skin mesh"))?;
        let pose = meshes.pose(id, mesh, asset.drawable_layout())?;
        if snapshot.is_some_and(|s| s.id != id || s.revision == 0) {
            return Err(GraphError::invalid_input(
                "expected a captured sample of the same pose",
            ));
        }
        let (revision, bounds, data) = snapshot
            .map_or((pose.revision, pose.bounds, &pose.data), |s| {
                (s.revision, s.bounds, &s.data)
            });
        if let Some(stream) = self.streams.get(&id)
            && stream.revision == revision
            && stream.mesh == mesh
        {
            return Ok(*stream);
        }
        if self.streams.len() == self.streams.capacity() && !self.streams.contains_key(&id) {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::Resources,
                self.streams.capacity(),
                Some(self.streams.len() + 1),
            ));
        }
        let (vertices, _uploaded) = match data {
            PoseData::Compute(palette) => {
                let bind = asset
                    .active
                    .as_ref()
                    .and_then(|a| a.buffers[3].as_ref())
                    .ok_or_else(|| {
                        GraphError::invalid_input("prepare the compute skin before drawing")
                    })?;
                let bind = graph.import_readonly_buffer("skin bind", bind)?;
                let (prepared, _) = pose.skin.compute.as_ref().expect("compute pose");
                (
                    prepared.add_pose(graph, bind, palette)?,
                    compute::PALETTE_BYTES,
                )
            }
            PoseData::Cpu { bytes, .. } => {
                let vertices = graph.buffer(
                    STREAM,
                    BufferDesc {
                        size: bytes.len() as u64,
                    },
                )?;
                graph.upload_buffer(UPLOAD, vertices, 0, bytes)?;
                (vertices, bytes.len())
            }
        };
        #[cfg(feature = "memory-profiling")]
        meshes
            .recorded_pose_bytes
            .fetch_add(_uploaded as u64, Ordering::Relaxed);
        let stream = PosedStream {
            mesh,
            revision,
            vertices,
            bounds,
        };
        self.streams.insert(id, stream);
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_preparation_and_registry_replacement_reuse_the_pose_budget() {
        let mut cache = FramePoses::default();
        let mut capacity = None;
        for _ in 0..10 {
            let (mut meshes, mesh, _) = skinned_triangle().unwrap();
            for _ in 0..3 {
                meshes.create_pose(mesh).unwrap();
            }
            for _ in 0..3 {
                cache.prepare_source(&meshes).unwrap();
                let current = (cache.streams.capacity(), cache.sources.capacity());
                assert_eq!(current, *capacity.get_or_insert(current));
            }
        }
    }

    #[test]
    fn compute_bounds_cover_blended_positions_and_failed_update_keeps_palette() {
        let vertices = [[-2., 1., 0.], [5., -3., 0.], [1., 2., 0.]]
            .map(|p| SurfaceVertex::new(p, [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
        let weights = [0., 0.25, 1.].map(|w| JointWeights {
            joints: [0, 1, u16::MAX, 2],
            weights: [w, 1. - w, 0., 0.],
        });
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })
        .unwrap();
        let data = MeshData::skinned_surface(&vertices, &[0, 1, 2], 3, &weights)
            .unwrap()
            .with_compute_skin(&ComputeSkinProgram::metadata())
            .unwrap();
        let mesh = meshes.create(data).unwrap();
        let id = meshes.create_pose(mesh).unwrap();
        let palette = [
            Transform::new([[-2., 0.5, 0., 3.], [0., 1., 0., -2.], [0., 0., 1., 0.]]).unwrap(),
            Transform::IDENTITY,
            Transform::new([[1., 0., 0., 1e20], [0., 1., 0., 0.], [0., 0., 1., 0.]]).unwrap(),
        ];
        meshes.set_joint_transforms(id, &palette).unwrap();
        let pose = &meshes.poses[&id];
        let bounds = pose.bounds;
        let revision = pose.revision;
        assert!(bounds.max()[0] < 100.);
        for (v, w) in vertices.iter().zip(weights) {
            let p = v
                .skinned(palette.into_iter().zip(w.weights))
                .unwrap()
                .position();
            for (i, x) in p.into_iter().enumerate() {
                assert!((bounds.min()[i]..=bounds.max()[i]).contains(&x));
            }
        }
        let extreme =
            Transform::new([[f32::MAX, 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]).unwrap();
        assert!(meshes.set_joint_transforms(id, &[extreme; 3]).is_err());
        let pose = &meshes.poses[&id];
        assert_eq!(pose.revision, revision);
        assert_eq!(pose.bounds.min(), bounds.min());
        let PoseData::Compute(stored) = &pose.data else {
            unreachable!()
        };
        assert_eq!(stored.as_slice(), palette);
    }

    #[cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
    #[test]
    fn held_cpu_pose_keeps_its_stream_when_the_live_pose_moves() {
        let (mut meshes, mesh, vertices) = skinned_triangle().unwrap();
        let id = meshes.create_pose(mesh).unwrap();
        let mut held = PoseSnapshot::prepare(&meshes, id, mesh).unwrap();
        let mut rejected_pool = crate::core::graph::GraphPool::new(Default::default(), 1).unwrap();
        let mut rejected = rejected_pool.begin().unwrap();
        let mut empty = FramePoses::default();
        empty.reserve(1);
        empty.begin(rejected.graph_id());
        assert!(
            empty
                .record_sample(&mut rejected, &meshes, id, mesh, Some(&held))
                .is_err()
        );
        held.capture(&meshes).unwrap();
        let moved = Transform::new([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 3.]]).unwrap();
        meshes.set_joint_transforms(id, &[moved]).unwrap();

        let mut pool = crate::core::graph::GraphPool::new(Default::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let mut poses = FramePoses::default();
        poses.reserve(1);
        poses.begin(graph.graph_id());
        let current = poses.record(&mut graph, &meshes, id, mesh).unwrap();
        let previous = poses
            .record_sample(&mut graph, &meshes, id, mesh, Some(&held))
            .unwrap();
        assert_ne!(current.vertices, previous.vertices);
        assert_eq!(current.bounds.min()[2], 3.);
        assert_eq!(previous.bounds.min()[2], 0.);
        let PoseData::Cpu { bytes, .. } = &held.data else {
            unreachable!()
        };
        assert_eq!(
            &bytes[..SurfaceVertex::STRIDE as usize],
            &vertices[0].encode()
        );
        assert!(meshes.remove_pose(id));
        assert!(held.capture(&meshes).is_err());
        assert!(
            poses
                .record_sample(&mut graph, &meshes, id, mesh, Some(&held))
                .is_err()
        );
    }

    #[test]
    fn rejects_invalid_weights_and_preserves_committed_pose_on_update_failure() {
        let vertices = [0., 1., 2.].map(|x| {
            SurfaceVertex::new([x, 0., 0.], [0., 0., 1.], [0., 1., 0., 1.], [0.; 2]).unwrap()
        });
        let weight = JointWeights {
            joints: [0; 4],
            weights: [1., 0., 0., 0.],
        };
        for invalid in [
            JointWeights {
                weights: [f32::NAN; 4],
                ..weight
            },
            JointWeights {
                joints: [1; 4],
                ..weight
            },
            JointWeights {
                weights: [0.; 4],
                ..weight
            },
        ] {
            assert!(MeshData::skinned_surface(&vertices, &[0, 1, 2], 1, &[invalid; 3]).is_err());
        }
        let proxy = crate::geometry::ShadowProxy {
            capsule: crate::geometry::ShadowCapsule::new([0.; 3], [0., 1., 0.], 0.1).unwrap(),
            joint: Some(0),
        };
        let data = MeshData::skinned_surface(&vertices, &[0, 1, 2], 1, &[weight; 3])
            .unwrap()
            .with_shadow_proxies(vec![proxy])
            .unwrap();
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })
        .unwrap();
        let mesh = meshes.create(data).unwrap();
        let id = meshes.create_pose(mesh).unwrap();
        let translated =
            Transform::new([[1., 0., 0., 4.], [0., 1., 0., 0.], [0., 0., 1., 0.]]).unwrap();
        meshes.set_joint_transforms(id, &[translated]).unwrap();
        let previous = &meshes.poses[&id];
        let PoseData::Cpu { bytes, .. } = &previous.data else {
            unreachable!()
        };
        let (bytes, bounds, revision) = (bytes.clone(), previous.bounds, previous.revision);
        // Only the last vertex overflows. Earlier vertices already touched the scratch buffer.
        let overflow =
            Transform::new([[f32::MAX, 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]).unwrap();
        assert!(meshes.set_joint_transforms(id, &[]).is_err());
        assert!(meshes.set_joint_transforms(id, &[overflow]).is_err());
        let current = &meshes.poses[&id];
        let PoseData::Cpu {
            bytes: current_bytes,
            ..
        } = &current.data
        else {
            unreachable!()
        };
        assert_eq!(
            current.posed_capsules,
            [proxy.capsule.transformed(translated).unwrap()]
        );
        assert_eq!(current_bytes, &bytes);
        assert_eq!(current.bounds.min(), bounds.min());
        assert_eq!(current.bounds.max(), bounds.max());
        assert_eq!(current.revision, revision);
        meshes.remove_pose(id);
        let fresh = meshes.create_pose(mesh).unwrap();
        assert_ne!(fresh, id);
        assert!(meshes.set_joint_transforms(id, &[translated]).is_err());
    }
}
