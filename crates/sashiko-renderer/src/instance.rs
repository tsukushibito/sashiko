//! Pipeline-independent instances, material slots and borrowed mesh streams.
use crate::{
    geometry::Transform,
    mesh::{Mesh, MeshHandle, MeshIndexRange, MeshStreams, SkinPoseId},
};
use sashiko_renderer_core::graph::{Graph, GraphError};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
};

/// Stable, process-unique binding. The pipeline owns the slot's contents and revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct MaterialSlot(std::num::NonZeroU64);

impl MaterialSlot {
    // Registry entries and shared coverage identities must never collide.
    pub fn fresh() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("material handle space exhausted");
        Self(std::num::NonZeroU64::new(id).expect("nonzero material identity"))
    }
}

/// Typed material bindings for renderers without a custom asset registry.
/// Two tables may bind the same slot, but never share a binding revision.
pub struct MaterialTable<T> {
    entries: HashMap<MaterialSlot, (u64, T)>,
}

impl<T> Default for MaterialTable<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

impl<T> MaterialTable<T> {
    pub fn insert(&mut self, value: T) -> MaterialSlot {
        let slot = MaterialSlot::fresh();
        self.entries.insert(slot, (slot.0.get(), value));
        slot
    }

    /// Bind an existing slot or replace its value at a change boundary.
    pub fn bind(&mut self, slot: MaterialSlot, value: T) -> Option<T> {
        self.entries
            .insert(slot, (MaterialSlot::fresh().0.get(), value))
            .map(|(_, value)| value)
    }

    pub fn remove(&mut self, slot: MaterialSlot) -> Option<T> {
        self.entries.remove(&slot).map(|(_, value)| value)
    }

    pub fn get(&self, slot: MaterialSlot) -> Result<&T, GraphError> {
        self.entries
            .get(&slot)
            .map(|(_, value)| value)
            .ok_or_else(|| GraphError::invalid_input("unbound material slot"))
    }
}

impl<T> crate::pipeline::MaterialBindings for MaterialTable<T> {
    fn revision(&self, slot: MaterialSlot) -> Result<u64, GraphError> {
        self.entries
            .get(&slot)
            .map(|(revision, _)| *revision)
            .ok_or_else(|| GraphError::invalid_input("unbound material slot"))
    }
}

/// Unique for each drawn object. Bump generation on respawn or teleport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MotionId {
    pub instance: u64,
    pub generation: u32,
}

/// Geometry and material selection, independent of any frame Graph or camera.
#[derive(Clone, Copy, Debug)]
pub struct Instance<E = ()> {
    /// Per-instance inputs interpreted by the owning renderer.
    pub surface: E,
    pub mesh: MeshHandle,
    /// Stable, per-view identity for moving opaque or masked triangles.
    pub motion: Option<MotionId>,
    pub material: MaterialSlot,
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
}
impl<E> Instance<E> {
    pub fn new(mesh: MeshHandle, material: MaterialSlot) -> Self
    where
        E: Default,
    {
        Self {
            surface: E::default(),
            mesh,
            motion: None,
            material,
            pose: None,
            index_range: None,
            transform: Transform::IDENTITY,
            sort_center: None,
            camera_visible: true,
            casts_shadow: true,
            tint: [1.; 4],
        }
    }
    #[must_use]
    pub fn with_motion(mut self, id: MotionId) -> Self {
        self.motion = Some(id);
        self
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

    pub fn select_range(&self, mut mesh: Mesh) -> Result<Mesh, GraphError> {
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

/// Geometry exposed to auxiliary passes, without camera or lighting settings.
pub struct Geometry<'a, E, M> {
    pub streams: MeshStreams<'a>,
    pub materials: &'a M,
    pub objects: &'a [Instance<E>],
}

impl<'a, E, M> Geometry<'a, E, M> {
    /// Supply the host's shared cache when more than one driver records this graph.
    #[must_use]
    pub fn with_poses(mut self, poses: &'a std::cell::RefCell<crate::mesh::FramePoses>) -> Self {
        self.streams = self.streams.with_poses(poses);
        self
    }

    pub fn new(
        meshes: &'a crate::mesh::Meshes,
        materials: &'a M,
        objects: &'a [Instance<E>],
    ) -> Self {
        Self {
            streams: meshes.streams(),
            materials,
            objects,
        }
    }
}
impl<E, M> Copy for Geometry<'_, E, M> {}
impl<E, M> Clone for Geometry<'_, E, M> {
    fn clone(&self) -> Self {
        *self
    }
}

/// Process-wide identity. Delayed selection or loading results cannot resolve
/// to another object after removal, including in another scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InstanceId(u64);

#[derive(Default)]
pub struct Scene<E = ()> {
    objects: Vec<Instance<E>>,
    ids: Vec<InstanceId>,
    indices: HashMap<InstanceId, usize>,
}

impl<E> Scene<E> {
    pub fn spawn(&mut self, object: Instance<E>) -> InstanceId {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = InstanceId(
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .expect("render instance identity space exhausted"),
        );
        self.indices.insert(id, self.objects.len());
        self.ids.push(id);
        self.objects.push(object);
        id
    }

    pub fn remove(&mut self, id: InstanceId) -> Option<Instance<E>> {
        let index = self.indices.remove(&id)?;
        self.ids.swap_remove(index);
        if let Some(moved) = self.ids.get(index) {
            self.indices.insert(*moved, index);
        }
        Some(self.objects.swap_remove(index))
    }

    pub fn instance_mut(&mut self, id: InstanceId) -> Option<&mut Instance<E>> {
        self.objects.get_mut(*self.indices.get(&id)?)
    }

    /// Apply the extracted changes as a unit. On stale input no pose changes.
    /// Duplicate entries take the final supplied pose.
    pub fn update_transforms(
        &mut self,
        changes: &[(InstanceId, Transform)],
    ) -> Result<(), InstanceId> {
        for &(id, _) in changes {
            if !self.indices.contains_key(&id) {
                return Err(id);
            }
        }
        for &(id, pose) in changes {
            self.objects[self.indices[&id]].transform = pose;
        }
        Ok(())
    }

    pub fn instances(&self) -> impl Iterator<Item = (InstanceId, &Instance<E>)> {
        self.ids.iter().copied().zip(&self.objects)
    }

    /// Borrow the exact storage consumed by the standard drawing path.
    pub fn objects(&self) -> &[Instance<E>] {
        &self.objects
    }
}
