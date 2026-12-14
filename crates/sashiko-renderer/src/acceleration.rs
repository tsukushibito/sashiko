//! Select one immutable ray tracing scene for a graph. Publication and
//! consumer versions advance together only on acceptance of that graph.
mod consumer;
use consumer::Consumer;
pub(crate) use consumer::HistoryUpdate;
mod scene;
mod schedule;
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
use scene::SceneVersion;
pub use scene::{BlasHandle, Geometry, Placement, RayTracingInstanceId, RayTracingScene};
use schedule::Schedule;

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
    // A budgeted build that has not yet reached a published TLAS.
    held: bool,
    blas: BottomLevel,
    query: Option<SizeQuery>,
    frame: Option<FrameId>,
    size: Option<CompactSize>,
}

struct Pending {
    graph: u64,
    scene: u64,
    target: SceneVersion,
    view: Option<RayTracingSceneView>,
    stats: AccelerationStructureStats,
}

pub struct AccelerationStructureManager {
    pub scene: RayTracingScene,
    pool: AccelerationPool,
    budget: BuildBudget,
    cache: Vec<Option<Cached>>,
    staged: Vec<Option<Cached>>,
    schedule: Schedule,
    consumers: Vec<Consumer>,
    input: Vec<Instance>,
    poses: FramePoses,
    pending: Option<Pending>,
    current: Option<RayTracingSceneView>,
    requested: SceneVersion,
    published: SceneVersion,
    revision: u64,
    stats: AccelerationStructureStats,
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
            schedule: Schedule::new(c.meshes),
            consumers: Vec::new(),
            input: Vec::with_capacity(c.pool.instances as usize),
            poses,
            pending: None,
            current: None,
            requested: SceneVersion::default(),
            published: SceneVersion::default(),
            revision: 0,
            stats: Default::default(),
        }))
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
        self.cancel_consumers();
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
    pub(crate) fn surface_mesh(
        &mut self,
        g: &mut Graph,
        input: SceneInput<'_>,
        p: Placement,
    ) -> Result<Mesh, GraphError> {
        let i = p.blas.index;
        let entry = self.scene.active(i).expect("live placement");
        // A staged replacement uses this graph's pose. An earlier build in
        // the wave uses its recorded sample, even if the raster pose moved.
        if self.staged[i].is_none()
            && self.cache[i].as_ref().is_some_and(|v| v.held)
            && let Some(id) = entry.geometry.pose
        {
            let mesh = entry.geometry.mesh;
            let stream =
                self.poses
                    .record_sample(g, input.meshes, id, mesh, entry.snapshot.as_ref())?;
            return input.meshes.import_geometry(g, mesh, Some(stream));
        }
        self.geometry(g, input.meshes, input.poses.map(|_| input), entry.geometry)
    }
    fn geometry(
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
        self.pool.collect();
        self.poses.begin(g.graph_id());
        let mut stats = AccelerationStructureStats::default();
        let mut target = self.requested.merge(self.scene.version);
        self.schedule.plan(
            &self.scene,
            meshes,
            &mut self.cache,
            eye,
            self.budget,
            &mut stats,
        )?;
        let result = self.record_builds(g, meshes, input, &mut stats, &mut target);
        let view = match result {
            Ok(view) => view,
            Err(e) => {
                self.cancel();
                return Err(e);
            }
        };
        let selected = view.as_ref().or(self.current.as_ref()).cloned();
        self.pending = Some(Pending {
            graph: g.graph_id(),
            scene: self.scene.version.content,
            target,
            view,
            stats,
        });
        Ok(selected)
    }

    fn build_geometry(
        &mut self,
        g: &mut Graph,
        meshes: &Meshes,
        input: Option<SceneInput<'_>>,
        stats: &mut AccelerationStructureStats,
        change: schedule::Change,
    ) -> Result<(), GraphError> {
        let schedule::Change {
            index: i,
            version,
            layout,
            ..
        } = change;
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
        let held = stats.deferred != 0 && key.pose.is_some();
        if held {
            self.scene.capture_pose(i, meshes);
        }
        self.staged[i] = Some(Cached {
            version,
            blas,
            held,
            query,
            frame: None,
            size: None,
        });
        Ok(())
    }

    fn record_builds(
        &mut self,
        g: &mut Graph,
        meshes: &Meshes,
        input: Option<SceneInput<'_>>,
        stats: &mut AccelerationStructureStats,
        target: &mut SceneVersion,
    ) -> Result<Option<RayTracingSceneView>, GraphError> {
        for k in 0..self.schedule.selected {
            self.build_geometry(g, meshes, input, stats, self.schedule.changes[k])?;
        }
        if stats.blas_builds > 0 {
            target.reset()
        } else if stats.refits > 0 {
            target.deform()
        }
        if stats.deferred != 0 {
            return Ok(None);
        }
        if self.budget.copies != 0 {
            self.compact(g, stats)?;
        }
        if *target == self.published && stats.compactions == 0 {
            return Ok(None);
        }
        self.build_scene(g, stats).map(Some)
    }

    fn build_scene(
        &mut self,
        g: &mut Graph,
        stats: &mut AccelerationStructureStats,
    ) -> Result<RayTracingSceneView, GraphError> {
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
        self.pool.scene(g, &self.input, self.current.as_ref())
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
            if let Some(blas) = self.pool.compact(g, &v.blas, size)? {
                stats.compactions += 1;
                stats.compact_bytes_saved += v.blas.bytes() - blas.bytes();
                self.staged[i] = Some(Cached {
                    version: v.version,
                    held: false,
                    blas,
                    query: None,
                    frame: None,
                    size: None,
                });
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
            target,
            view,
            mut stats,
            ..
        } = self.pending.take().unwrap();
        self.schedule.accept(&self.staged);
        self.accept_consumers();
        for (item, new) in self.cache.iter_mut().zip(&mut self.staged) {
            if let Some(mut v) = new.take() {
                if v.query.is_some() {
                    v.frame = Some(receipt.id());
                }
                *item = Some(v);
            }
            if let Some(v) = item {
                if view.is_some() {
                    v.held = false;
                }
                stats.resident_meshes += 1;
                stats.resident_blas_bytes += v.blas.bytes();
            }
        }
        self.requested = target;
        if let Some(view) = view {
            self.current = Some(view);
            if self.published != target {
                self.published = target;
                self.revision = self
                    .revision
                    .checked_add(1)
                    .expect("AS revisions exhausted");
            }
        } else {
            stats.instances = self.stats.instances;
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
