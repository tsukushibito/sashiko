//! Bounded placement table. A mesh/LOD/pose tuple has exactly one BLAS.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);
fn generation() -> u64 {
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
        .expect("scene generations exhausted")
}
/// Independent monotonic stamps let a consumer catch up across skipped
/// submissions, including an edit followed by a pure transform or compaction.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(crate) struct SceneVersion {
    pub content: u64,
    pub surfaces: u64,
    pub history: u64,
}
impl SceneVersion {
    pub(super) fn reset(&mut self) {
        let id = generation();
        *self = Self {
            content: id,
            surfaces: id,
            history: id,
        };
    }
    pub(super) fn deform(&mut self) {
        self.content = generation();
        self.surfaces = self.content;
    }
    pub(super) fn merge(self, other: Self) -> Self {
        Self {
            content: self.content.max(other.content),
            surfaces: self.surfaces.max(other.surfaces),
            history: self.history.max(other.history),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlasHandle {
    pub(super) index: usize,
    generation: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RayTracingInstanceId {
    index: usize,
    generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Geometry {
    pub mesh: MeshHandle,
    pub lod: u16,
    pub pose: Option<SkinPoseId>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub blas: BlasHandle,
    /// Row-major object-to-world affine transform.
    pub transform: [[f32; 4]; 3],
    pub record_offset: u32,
    pub mask: u8,
}
impl Placement {
    pub fn new(blas: BlasHandle, record_offset: u32) -> Self {
        Self {
            blas,
            record_offset,
            mask: 255,
            transform: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        }
    }
}
pub(super) struct Entry {
    pub handle: BlasHandle,
    pub geometry: Geometry,
    pub snapshot: Option<crate::mesh::PoseSnapshot>,
    refs: usize,
}
pub struct RayTracingScene {
    pub(super) version: SceneVersion,
    pub(super) meshes: Vec<Option<Entry>>,
    pub(super) placements: Vec<Option<(RayTracingInstanceId, Placement)>>,
    lookup: std::collections::HashMap<Geometry, BlasHandle>,
}
impl RayTracingScene {
    pub fn new(meshes: usize, instances: usize) -> Self {
        let mut version = SceneVersion::default();
        version.reset();
        Self {
            version,
            meshes: (0..meshes).map(|_| None).collect(),
            placements: vec![None; instances],
            lookup: std::collections::HashMap::with_capacity(meshes),
        }
    }
    /// Configuration boundary. Reserve one pose sample per distinct
    /// skinned geometry for multi-frame construction.
    pub fn register(
        &mut self,
        meshes: &Meshes,
        geometry: Geometry,
    ) -> Result<BlasHandle, GraphError> {
        if let Some(&handle) = self.lookup.get(&geometry) {
            return Ok(handle);
        }
        let index = self
            .meshes
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| capacity("BLAS cache", self.meshes.len()))?;
        let handle = BlasHandle {
            index,
            generation: generation(),
        };
        self.meshes[index] = Some(Entry {
            handle,
            geometry,
            snapshot: geometry
                .pose
                .map(|id| crate::mesh::PoseSnapshot::prepare(meshes, id, geometry.mesh))
                .transpose()?,
            refs: 0,
        });
        self.lookup.insert(geometry, handle);
        Ok(handle)
    }
    fn get(&self, h: BlasHandle) -> Result<&Entry, GraphError> {
        self.meshes
            .get(h.index)
            .and_then(Option::as_ref)
            .filter(|e| e.handle == h)
            .ok_or_else(|| GraphError::invalid_input("stale or foreign BLAS handle"))
    }
    pub fn unregister(&mut self, h: BlasHandle) -> Result<(), GraphError> {
        let entry = self.get(h)?;
        if entry.refs != 0 {
            return Err(GraphError::invalid_input("BLAS still has placements"));
        }
        let geometry = entry.geometry;
        self.lookup.remove(&geometry);
        self.meshes[h.index] = None;
        Ok(())
    }
    fn validate(&self, p: Placement) -> Result<(), GraphError> {
        self.get(p.blas)?;
        if p.record_offset >= 1 << 24 || !core_as::invertible(p.transform) {
            return Err(GraphError::invalid_input("invalid ray placement"));
        }
        Ok(())
    }
    pub fn add(&mut self, p: Placement) -> Result<RayTracingInstanceId, GraphError> {
        self.validate(p)?;
        let index = self
            .placements
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| capacity("TLAS instances", self.placements.len()))?;
        let id = RayTracingInstanceId {
            index,
            generation: generation(),
        };
        self.placements[index] = Some((id, p));
        self.meshes[p.blas.index].as_mut().unwrap().refs += 1;
        self.invalidate();
        Ok(id)
    }
    pub fn placement(&self, id: RayTracingInstanceId) -> Result<Placement, GraphError> {
        self.placements
            .get(id.index)
            .copied()
            .flatten()
            .filter(|(i, _)| *i == id)
            .map(|(_, p)| p)
            .ok_or_else(|| GraphError::invalid_input("stale or foreign ray instance"))
    }
    pub fn update(&mut self, id: RayTracingInstanceId, p: Placement) -> Result<(), GraphError> {
        let old = self.placement(id)?;
        if p == old {
            return Ok(());
        }
        self.validate(p)?;
        self.meshes[old.blas.index].as_mut().unwrap().refs -= 1;
        self.meshes[p.blas.index].as_mut().unwrap().refs += 1;
        self.placements[id.index] = Some((id, p));
        if old.blas != p.blas || old.record_offset != p.record_offset {
            self.invalidate();
        } else if old
            .transform
            .iter()
            .zip(p.transform)
            .any(|(a, b)| a[..3] != b[..3])
        {
            self.version.deform();
        } else {
            // Translations and visibility masks need only a new TLAS.
            self.version.content = generation();
        }
        Ok(())
    }
    pub fn remove(&mut self, id: RayTracingInstanceId) -> Result<(), GraphError> {
        let old = self.placement(id)?;
        self.meshes[old.blas.index].as_mut().unwrap().refs -= 1;
        self.placements[id.index] = None;
        self.invalidate();
        Ok(())
    }
    /// Signal a material change without changing the geometry.
    pub fn invalidate(&mut self) {
        self.version.reset();
    }
    pub(super) fn capture_pose(&mut self, index: usize, meshes: &Meshes) {
        let entry = self.meshes[index].as_mut().expect("scheduled geometry");
        let pose = entry.geometry.pose.expect("deformable geometry");
        entry
            .snapshot
            .as_mut()
            .expect("reserved pose")
            .capture(meshes, pose);
    }

    pub(super) fn active(&self, index: usize) -> Option<&Entry> {
        self.meshes[index].as_ref().filter(|e| e.refs > 0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        mesh::{MeshCapacity, MeshData},
        pbr::PbrVertex,
    };
    fn fixture() -> (Meshes, Geometry) {
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })
        .unwrap();
        let v = PbrVertex::new([0.; 3], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2]).unwrap();
        let mesh = meshes
            .create(MeshData::surface(&[v; 3], &[0, 1, 2]).unwrap())
            .unwrap();
        let geo = Geometry {
            mesh,
            lod: 0,
            pose: None,
        };
        (meshes, geo)
    }
    #[test]
    fn moving_reorienting_and_repainting_invalidate_distinct_inputs() {
        let (meshes, geo) = fixture();
        let mut s = RayTracingScene::new(1, 1);
        let a = s.register(&meshes, geo).unwrap();
        let p = s.add(Placement::new(a, 0)).unwrap();
        let before = s.version;
        let mut object = s.placement(p).unwrap();
        object.transform[2][3] = 2.;
        s.update(p, object).unwrap();
        assert_ne!(before.content, s.version.content);
        assert_eq!(before.surfaces, s.version.surfaces);
        object.transform[1][1] = 2.;
        s.update(p, object).unwrap();
        assert_ne!(before.surfaces, s.version.surfaces);
        assert_eq!(before.history, s.version.history);
        s.invalidate();
        assert_ne!(before.history, s.version.history);
    }
    #[test]
    fn shares_only_matching_versions_and_rejects_dangling_references() {
        let (meshes, geo) = fixture();
        let mut s = RayTracingScene::new(2, 2);
        let a = s.register(&meshes, geo).unwrap();
        let b = s.register(&meshes, Geometry { lod: 1, ..geo }).unwrap();
        assert_ne!(a, b);
        assert_eq!(a, s.register(&meshes, geo).unwrap());
        let p = s.add(Placement::new(a, 0)).unwrap();
        let q = s.add(Placement::new(a, 1)).unwrap();
        assert!(s.add(Placement::new(b, 2)).is_err());
        s.update(p, Placement::new(b, 0)).unwrap();
        assert!(s.unregister(a).is_err());
        s.remove(q).unwrap();
        s.unregister(a).unwrap();
        assert_ne!(a, s.register(&meshes, geo).unwrap());
        assert!(s.update(p, Placement::new(a, 0)).is_err());
        assert!(s.remove(q).is_err());
    }
}
