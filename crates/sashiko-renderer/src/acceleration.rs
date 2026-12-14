//! Shared, bounded runtime ray-tracing scene. Record once before all consumers,
//! accept only the matching queue receipt, and resolve size queries on retirement.
mod scene;
use crate::{
    core::{
        acceleration::{
            self as core_as, AccelerationPool, BottomLevel, CompactSize, Instance, SizeQuery,
        },
        graph::{Graph, GraphCapacityKind, GraphError},
        runtime::{ExecutionError, FrameCompletion, FrameId, FrameSubmission, Runtime},
    },
    mesh::{FramePoses, MeshHandle, Meshes, SkinPoseId},
    pipeline::{Mesh, SceneInput},
};
pub use core_as::{
    CompactionClass, GeometryClass, PoolConfig, RayTracingSceneView, TriangleLayout,
};
pub use scene::{BlasHandle, Geometry, Placement, RayTracingInstanceId, RayTracingScene};

#[derive(Clone, Copy, Debug)]
pub struct BuildBudget {
    pub blas_builds: usize,
    pub triangles: u64,
    pub copies: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct AccelerationStructureConfig<'a> {
    pub pool: PoolConfig<'a>,
    pub meshes: usize,
    pub budget: BuildBudget,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct AccelerationStructureStats {
    pub reserved_bytes: u64,
    pub scratch_bytes: u64,
    pub occupied_bytes: u64,
    pub resident_blas_bytes: u64,
    pub blas_builds: usize,
    pub refits: usize,
    pub compactions: usize,
    pub compact_bytes_saved: u64,
    pub triangles: u64,
    pub tlas_builds: usize,
    pub tlas_updates: usize,
    pub deferred: usize,
    pub instances: usize,
    pub resident_meshes: usize,
}
fn capacity(name: &'static str, limit: usize) -> GraphError {
    GraphError::capacity_error(GraphCapacityKind::InputRecords(name), limit, None)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Version {
    handle: BlasHandle,
    resident: u64,
    pose: u64,
}
struct Cached {
    version: Version,
    blas: BottomLevel,
    query: Option<SizeQuery>,
    frame: Option<FrameId>,
    size: Option<CompactSize>,
}
struct Change {
    index: usize,
    version: Version,
    layout: TriangleLayout,
    age: u32,
    replacement: bool,
}
struct Pending {
    graph: u64,
    scene: u64,
    view: Option<RayTracingSceneView>,
    stats: AccelerationStructureStats,
    lighting_changed: bool,
}
pub struct AccelerationStructureManager {
    pub scene: RayTracingScene,
    pool: AccelerationPool,
    budget: BuildBudget,
    cache: Vec<Option<Cached>>,
    staged: Vec<Option<Cached>>,
    age: Vec<u32>,
    distance: Vec<f32>,
    changes: Vec<Change>,
    input: Vec<Instance>,
    poses: FramePoses,
    pending: Option<Pending>,
    current: Option<RayTracingSceneView>,
    scene_version: u64,
    revision: u64,
    stats: AccelerationStructureStats,
    dirty: bool,
}
impl AccelerationStructureManager {
    pub fn prepare(
        rt: &Runtime,
        c: AccelerationStructureConfig<'_>,
    ) -> crate::pipeline::PipelineResult<Option<Self>> {
        if c.meshes == 0
            || c.budget.blas_builds == 0
            || c.pool
                .geometries
                .iter()
                .any(|k| u64::from(k.layout.triangles) > c.budget.triangles)
        {
            return Err("AS budget cannot fit one build".into());
        }
        let Some(pool) = rt.prepare_acceleration(c.pool)? else {
            return Ok(None);
        };
        let mut poses = FramePoses::default();
        poses.reserve(c.meshes);
        let slots = || (0..c.meshes).map(|_| None).collect();
        Ok(Some(Self {
            scene: RayTracingScene::new(c.meshes, c.pool.instances as usize),
            pool,
            budget: c.budget,
            cache: slots(),
            staged: slots(),
            age: vec![0; c.meshes],
            distance: vec![f32::INFINITY; c.meshes],
            changes: Vec::with_capacity(c.meshes),
            input: Vec::with_capacity(c.pool.instances as usize),
            poses,
            pending: None,
            current: None,
            scene_version: 0,
            revision: 0,
            stats: Default::default(),
            dirty: false,
        }))
    }
    /// The selected generation and whether lighting inputs must be refreshed.
    pub(crate) fn selected(&self, g: &Graph) -> Result<(&RayTracingSceneView, bool), GraphError> {
        let pending = self
            .pending
            .as_ref()
            .filter(|p| p.graph == g.graph_id() && p.scene == self.scene.revision)
            .ok_or_else(|| GraphError::invalid_input("record AS after the last scene edit"))?;
        let s = pending
            .view
            .as_ref()
            .or(self.current.as_ref())
            .ok_or_else(|| GraphError::invalid_input("no complete AS scene"))?;
        Ok((s, pending.view.is_some() && pending.lighting_changed))
    }
    pub(crate) fn surface(&self, index: usize) -> Option<(Geometry, Placement)> {
        let (_, placement) = self.scene.placements.get(index).copied().flatten()?;
        Some((self.scene.active(placement.blas.index)?.geometry, placement))
    }
    pub(crate) fn surface_count(&self) -> usize {
        self.scene.placements.len()
    }
    pub fn stats(&self) -> AccelerationStructureStats {
        self.stats
    }
    pub fn current(&self) -> Option<&RayTracingSceneView> {
        self.current.as_ref()
    }
    /// Content revision for temporal consumers. A pure compact copy preserves it.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.staged.fill_with(|| None);
        self.input.clear();
    }
    /// Use within ViewFrame::with_geometry to share the posed streams.
    pub fn record_view(
        &mut self,
        g: &mut Graph,
        input: SceneInput<'_>,
        eye: [f32; 3],
    ) -> Result<Option<RayTracingSceneView>, GraphError> {
        self.record_inner(g, input.meshes, Some(input), eye)
    }
    /// Host graphs without a raster view can supply just the mesh registry.
    pub fn record(
        &mut self,
        g: &mut Graph,
        meshes: &Meshes,
        eye: [f32; 3],
    ) -> Result<Option<RayTracingSceneView>, GraphError> {
        self.record_inner(g, meshes, None, eye)
    }
    pub(crate) fn geometry(
        &mut self,
        g: &mut Graph,
        meshes: &Meshes,
        input: Option<SceneInput<'_>>,
        key: Geometry,
    ) -> Result<Mesh, GraphError> {
        let stream = match key.pose {
            Some(id) => Some(match input {
                Some(view) => view.pose_stream(g, id, key.mesh)?,
                None => self.poses.record(g, meshes, id, key.mesh)?,
            }),
            None => None,
        };
        meshes.import_geometry(g, key.mesh, stream)
    }
    fn record_inner(
        &mut self,
        g: &mut Graph,
        meshes: &Meshes,
        input: Option<SceneInput<'_>>,
        eye: [f32; 3],
    ) -> Result<Option<RayTracingSceneView>, GraphError> {
        if self.pending.is_some() {
            return Err(GraphError::invalid_input(
                "accept or cancel previous AS recording",
            ));
        }
        if self.scene.meshes.len() != self.cache.len()
            || self.scene.placements.len() > self.input.capacity()
            || !eye.iter().all(|x| x.is_finite())
        {
            return Err(GraphError::invalid_input("incompatible AS scene or eye"));
        }
        self.cancel();
        self.pool.collect();
        self.poses.begin(g.graph_id());
        self.changes.clear();
        let mut stats = AccelerationStructureStats::default();
        for i in 0..self.cache.len() {
            if self.cache[i].as_ref().is_some_and(|v| {
                self.scene.meshes[i]
                    .as_ref()
                    .is_none_or(|e| e.handle != v.version.handle)
            }) {
                self.cache[i] = None;
                self.age[i] = 0;
            }
            let Some(entry) = self.scene.active(i) else {
                continue;
            };
            let key = entry.geometry;
            let Some(resident) = meshes.resident_revision(key.mesh) else {
                meshes
                    .source_revision(key.mesh)
                    .map_err(|_| GraphError::invalid_input("unregistered ray mesh"))?;
                stats.deferred += 1;
                continue;
            };
            let version = Version {
                handle: entry.handle,
                resident,
                pose: match key.pose {
                    Some(id) => meshes.pose_metadata(id, key.mesh)?.1,
                    None => 0,
                },
            };
            if self.cache[i].as_ref().is_some_and(|v| v.version == version) {
                continue;
            }
            let layout = meshes.ray_layout(key.mesh, key.pose.is_some())?;
            self.changes.push(Change {
                index: i,
                version,
                layout,
                age: self.age[i],
                replacement: self.cache[i].is_some(),
            });
        }
        if self.changes.len() > 1 {
            self.distance.fill(f32::INFINITY);
            for (_, p) in self.scene.placements.iter().flatten() {
                let distance = (0..3)
                    .map(|k| (p.transform[k][3] - eye[k]).powi(2))
                    .sum::<f32>();
                let nearest = &mut self.distance[p.blas.index];
                *nearest = nearest.min(distance);
            }
        }
        self.changes.sort_unstable_by(|a, b| {
            b.age
                .cmp(&a.age)
                .then(b.replacement.cmp(&a.replacement))
                .then(self.distance[a.index].total_cmp(&self.distance[b.index]))
                .then(a.index.cmp(&b.index))
        });
        for k in 0..self.changes.len() {
            let Change {
                index: i,
                version,
                layout,
                ..
            } = self.changes[k];
            let cost = u64::from(layout.triangles);
            if stats.blas_builds + stats.refits >= self.budget.blas_builds
                || cost > self.budget.triangles - stats.triangles
            {
                stats.deferred += 1;
                continue;
            }
            let key = self.scene.active(i).unwrap().geometry;
            let mesh = self.geometry(g, meshes, input, key)?;
            let source = self.cache[i]
                .as_ref()
                .filter(|v| v.version.resident == version.resident && layout.deformable)
                .map(|v| &v.blas);
            // SAFETY: Resident indices are validated by GeometryData and imported
            // read-only. Meshes guarantees float3 positions and the skin uses the
            // original indices. A different mesh/pose/geometry revision always
            // creates a fresh BLAS. Only pose transforms may change on refit.
            #[allow(unsafe_code)]
            let (blas, query) = unsafe {
                self.pool
                    .triangles(g, layout, mesh.vertices, mesh.indices, source)
            }?;
            if source.is_some() {
                stats.refits += 1
            } else {
                stats.blas_builds += 1
            }
            stats.triangles += cost;
            self.staged[i] = Some(Cached {
                version,
                blas,
                query,
                frame: None,
                size: None,
            });
        }
        let lighting_changed =
            self.scene_version != self.scene.revision || self.dirty || !self.changes.is_empty();
        if stats.deferred == 0 && self.budget.copies != 0 {
            self.compact(g, &mut stats)?;
        }
        let view = if stats.deferred == 0 && (lighting_changed || stats.compactions > 0) {
            for (_, p) in self.scene.placements.iter().flatten() {
                let i = p.blas.index;
                let cached = self.staged[i].as_ref().or(self.cache[i].as_ref()).unwrap();
                self.input.push(Instance {
                    blas: cached.blas.clone(),
                    transform: p.transform,
                    record_offset: p.record_offset,
                    mask: p.mask,
                });
            }
            stats.instances = self.input.len();
            if self.current.is_some() && stats.instances == self.stats.instances {
                stats.tlas_updates = 1
            } else {
                stats.tlas_builds = 1
            }
            Some(self.pool.scene(g, &self.input, self.current.as_ref())?)
        } else {
            stats.instances = self.stats.instances;
            None
        };
        let selected = view.as_ref().or(self.current.as_ref()).cloned();
        self.pending = Some(Pending {
            graph: g.graph_id(),
            scene: self.scene.revision,
            view,
            stats,
            lighting_changed,
        });
        Ok(selected)
    }
    fn compact(
        &mut self,
        g: &mut Graph,
        stats: &mut AccelerationStructureStats,
    ) -> Result<(), GraphError> {
        for (i, item) in self.cache.iter().enumerate() {
            if stats.compactions == self.budget.copies {
                break;
            }
            let Some(v) = item else { continue };
            let Some(size) = &v.size else { continue };
            if self.scene.active(i).is_none() || self.staged[i].is_some() {
                continue;
            }
            match self.pool.compact(g, &v.blas, size) {
                Ok(Some(blas)) => {
                    stats.compactions += 1;
                    stats.compact_bytes_saved += v.blas.bytes() - blas.bytes();
                    self.staged[i] = Some(Cached {
                        version: v.version,
                        blas,
                        query: None,
                        frame: None,
                        size: None,
                    });
                }
                Ok(None) => {}
                Err(e)
                    if e.capacity().is_some_and(|x| {
                        matches!(x.kind, GraphCapacityKind::InputRecords("AS slots"))
                    }) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    pub fn accept(&mut self, receipt: &FrameSubmission) -> Result<(), GraphError> {
        if self
            .pending
            .as_ref()
            .is_none_or(|p| p.graph != receipt.graph_id())
        {
            return Err(GraphError::invalid_input(
                "AS receipt belongs to another graph",
            ));
        }
        let Pending {
            scene,
            view,
            mut stats,
            lighting_changed,
            ..
        } = self.pending.take().unwrap();
        for c in &self.changes {
            self.age[c.index] = if self.staged[c.index].is_some() {
                0
            } else {
                self.age[c.index].saturating_add(1)
            };
        }
        for (item, new) in self.cache.iter_mut().zip(&mut self.staged) {
            if let Some(mut v) = new.take() {
                if v.query.is_some() {
                    v.frame = Some(receipt.id());
                }
                *item = Some(v);
            }
            if let Some(v) = item {
                stats.resident_meshes += 1;
                stats.resident_blas_bytes += v.blas.bytes();
            }
        }
        if let Some(view) = view {
            self.current = Some(view);
            self.scene_version = scene;
            if lighting_changed {
                self.revision = self
                    .revision
                    .checked_add(1)
                    .expect("AS revisions exhausted");
            }
            self.dirty = false;
        } else {
            self.dirty |= lighting_changed;
        }
        self.input.clear();
        stats.reserved_bytes = self.pool.reserved_bytes();
        stats.scratch_bytes = self.pool.scratch_bytes();
        stats.occupied_bytes = self.pool.occupied_bytes();
        self.stats = stats;
        Ok(())
    }
    /// Only consume the size readbacks belonging to this completed frame.
    pub fn retire(&mut self, frame: &mut FrameCompletion) -> Result<(), ExecutionError> {
        for cached in self.cache.iter_mut().flatten() {
            if cached.frame == Some(frame.id()) {
                let size = cached.query.as_ref().unwrap().resolve(frame)?;
                cached.query = None;
                cached.frame = None;
                if size.bytes() < cached.blas.bytes() {
                    cached.size = Some(size)
                }
            }
        }
        self.pool.collect();
        Ok(())
    }
}
