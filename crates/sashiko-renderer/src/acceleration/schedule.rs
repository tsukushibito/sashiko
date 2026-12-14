//! Compute a bounded wave of BLAS builds. A pose built in a partial
//! submission stays eligible for the next TLAS even if animation continues.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Change {
    pub index: usize,
    pub version: Version,
    pub layout: TriangleLayout,
    age: u32,
    replacement: bool,
}

pub(super) struct Schedule {
    pub changes: Vec<Change>,
    pub selected: usize,
    age: Vec<u32>,
    distance: Vec<f32>,
}
impl Schedule {
    pub fn new(meshes: usize) -> Self {
        Self {
            changes: Vec::with_capacity(meshes),
            selected: 0,
            age: vec![0; meshes],
            distance: vec![f32::INFINITY; meshes],
        }
    }
    pub fn plan(
        &mut self,
        scene: &RayTracingScene,
        meshes: &Meshes,
        cache: &mut [Option<Cached>],
        eye: [f32; 3],
        budget: BuildBudget,
        stats: &mut AccelerationStructureStats,
    ) -> Result<(), GraphError> {
        self.changes.clear();
        for (i, slot) in cache.iter_mut().enumerate() {
            if slot.as_ref().is_some_and(|v| {
                scene.meshes[i]
                    .as_ref()
                    .is_none_or(|e| e.handle != v.version.handle)
            }) {
                *slot = None;
                self.age[i] = 0;
            }
            let Some(entry) = scene.active(i) else {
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
            if slot
                .as_ref()
                .is_some_and(|v| v.version == version || (v.held && v.version.resident == resident))
            {
                continue;
            }
            let layout = meshes.ray_layout(key.mesh, key.pose.is_some())?;
            if u64::from(layout.triangles) > budget.triangles {
                // A replacement asset outside the originally prepared classes
                // cannot make progress by waiting for a later frame.
                return Err(GraphError::capacity_error(
                    GraphCapacityKind::InputRecords("AS triangles"),
                    budget.triangles as usize,
                    Some(layout.triangles as usize),
                ));
            }
            self.changes.push(Change {
                index: i,
                version,
                layout,
                age: self.age[i],
                replacement: slot.is_some(),
            });
        }
        self.prioritize(scene, eye);
        self.selected = self.allocate(budget, stats);
        Ok(())
    }

    fn prioritize(&mut self, scene: &RayTracingScene, eye: [f32; 3]) {
        if self.changes.len() > 1 {
            self.distance.fill(f32::INFINITY);
            for (_, p) in scene.placements.iter().flatten() {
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
    }
    fn allocate(&mut self, budget: BuildBudget, stats: &mut AccelerationStructureStats) -> usize {
        let mut selected = 0;
        for i in 0..self.changes.len() {
            let cost = u64::from(self.changes[i].layout.triangles);
            if selected == budget.blas_builds || cost > budget.triangles - stats.triangles {
                stats.deferred += 1;
            } else {
                stats.triangles += cost;
                self.changes.swap(selected, i);
                selected += 1;
            }
        }
        selected
    }
    pub fn accept(&mut self, staged: &[Option<Cached>]) {
        for c in &self.changes {
            self.age[c.index] = if staged[c.index].is_some() {
                0
            } else {
                self.age[c.index].saturating_add(1)
            };
        }
    }
}
