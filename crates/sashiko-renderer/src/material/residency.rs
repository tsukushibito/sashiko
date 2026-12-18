//! GPU registrations owned by the material registry.
use super::*;
use sashiko_renderer_core::runtime::{ExecutionError, Runtime};
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
    graph::BufferDesc,
};
use std::collections::{BTreeMap, BTreeSet};

/// The startup plan and scene replacement use the same persistent buffer
/// classes. A block is shared by all views and in-flight frames. Only a
/// revision that still needs uploading contributes to the transfer budget.
#[derive(Default)]
pub(crate) struct MaterialReservations {
    frame_maps: Vec<ImageDesc>,
    blocks: BTreeMap<usize, usize>,
    uploads: usize,
    bytes: usize,
}

impl MaterialReservations {
    pub(crate) fn include(&mut self, material: &PbrMaterial) -> Result<(), GraphError> {
        if let PbrSource::Compiled(c) = &material.source {
            for (map, _) in &c.maps {
                if let TextureImage::Frame(desc, _) = map.image {
                    self.frame_maps.push(desc);
                }
            }
        }
        if let Some(size) = material.reservation_size() {
            // Already registered revisions keep their leases. Mutable blocks
            // belong to the pipeline's transient working set.
            self.bytes = self
                .bytes
                .checked_add(size)
                .ok_or_else(|| GraphError::invalid_input("material upload capacity overflow"))?;
            self.uploads += 1;
            *self.blocks.entry(size).or_default() += 1;
        }
        Ok(())
    }

    /// The number and size of per-view transfers are part of the working
    /// set, independent of the material order, handles and pixel contents.
    pub(crate) fn take_frame_layout(&mut self) -> Vec<ImageDesc> {
        self.frame_maps
            .sort_unstable_by_key(|desc| (desc.width, desc.height));
        std::mem::take(&mut self.frame_maps)
    }

    /// One resolution per visible material per view, shared across its draws.
    pub(crate) fn reserve_frame_maps(&self, prep: &mut Preparation) -> crate::PipelineResult<()> {
        for &desc in &self.frame_maps {
            prep.reserve_transient_image(FRAME_MAP, desc)?;
            prep.add_graph_requirements(GraphRequirements {
                passes: 1,
                accesses: 1,
                name_bytes: FRAME_MAP.len(),
                upload_bytes: usize::try_from(crate::pipeline::transfer_footprint(desc)?)?,
                ..Default::default()
            })?;
        }
        Ok(())
    }

    /// Only unassigned slots have to accommodate every installed layout.
    pub(crate) fn additional(
        &mut self,
        sizes: BTreeSet<usize>,
        slots: usize,
    ) -> Result<(), GraphError> {
        for size in sizes {
            let count = self.blocks.entry(size).or_default();
            *count = count.checked_add(slots).ok_or_else(|| {
                GraphError::invalid_input("material reservation capacity overflow")
            })?;
        }
        Ok(())
    }

    pub(crate) fn reserve(
        self,
        preparation: &mut Preparation,
        mesh_transfer: u64,
    ) -> Result<u64, GraphError> {
        let blocks: Vec<_> = self
            .blocks
            .into_iter()
            .map(|(size, count)| ResourceClass::Buffer {
                desc: BufferDesc { size: size as u64 },
                count,
            })
            .collect();
        // Geometry and arguments are uploaded in separate submissions.
        let transfer = mesh_transfer.max(self.bytes as u64);
        preparation.add_requirements(
            GraphRequirements {
                resources: self.uploads,
                passes: self.uploads,
                accesses: self.uploads,
                upload_bytes: usize::try_from(transfer)
                    .map_err(|_| GraphError::invalid_input("asset transfer capacity overflow"))?,
                name_bytes: self
                    .uploads
                    .checked_mul(2 * "material factors".len())
                    .ok_or_else(|| GraphError::invalid_input("material name capacity overflow"))?,
                ..Default::default()
            },
            WorkingSet {
                resources: &blocks,
                ..Default::default()
            },
        )?;
        Ok(transfer)
    }
}

pub(crate) struct MaterialCheckpoint {
    original: Vec<(MaterialHandle, Arc<MaterialInstance>)>,
    upload_bytes: usize,
    uniform_start: usize,
}

impl MaterialCheckpoint {
    pub(crate) fn begin(
        materials: &Materials,
        selected: &BTreeSet<MaterialHandle>,
        runtime: &mut Runtime,
    ) -> Result<Self, crate::AssetPrepareError> {
        materials.prepare_samplers(runtime, selected.iter().copied())?;
        let mut original = Vec::new();
        let mut upload_bytes = 0usize;
        for &handle in selected {
            let entry = &materials.entries[&handle];
            match entry.as_ref() {
                MaterialInstance::Pbr(p) => {
                    if let Some(size) = p.upload_size() {
                        original.push((handle, entry.clone()));
                        upload_bytes = upload_bytes.checked_add(size).ok_or_else(|| {
                            GraphError::invalid_input("material upload capacity overflow")
                        })?;
                    }
                    if let PbrSource::Compiled(c) = &p.source {
                        for (image, _) in &c.maps {
                            if let Some(image) = image.snapshot() {
                                runtime.refresh_image(image.key())?;
                            }
                        }
                    }
                    if let Some(resident) = p.resident_arguments() {
                        runtime.refresh_buffer(resident.buffer.key())?;
                    }
                    if let PbrSource::Special(s) = &p.source {
                        for image in [
                            &s.textures.base_color,
                            &s.textures.normal,
                            &s.textures.orm,
                            &s.textures.emissive,
                        ]
                        .into_iter()
                        .flatten()
                        {
                            runtime
                                .refresh_image(image.snapshot().expect("typed texture").key())?;
                        }
                    }
                }
                MaterialInstance::Custom(m) => {
                    for p in m.definition().parameters() {
                        if let Some(Value::Texture(image)) = m.value(p.name()) {
                            runtime.refresh_image(image.key())?;
                        }
                    }
                }
                MaterialInstance::Unlit(_) => {}
            }
        }
        Ok(Self {
            original,
            upload_bytes,
            uniform_start: materials.owned_uniforms.len(),
        })
    }

    pub(crate) fn upload(
        &self,
        materials: &mut Materials,
        runtime: &mut Runtime,
    ) -> Result<Option<sashiko_renderer_core::runtime::FrameId>, crate::AssetPrepareError> {
        let count = self.original.len();
        if count == 0 {
            return Ok(None);
        }
        // Exported buffer provenance may keep its upload Graph alive after fence
        // completion. Give this revision its own storage outside the frame pool.
        let size = |per: usize| {
            count
                .checked_mul(per)
                .ok_or_else(|| GraphError::invalid_input("material upload capacity overflow"))
        };
        let mut pool = sashiko_renderer_core::graph::GraphPool::new(
            sashiko_renderer_core::graph::GraphCapacity {
                resources: count,
                passes: count,
                accesses: count,
                draws: 0,
                raster_constant_words: Some(0),
                bindings: 0,
                attachments: 0,
                dependencies: 0,
                initial_ranges: 0,
                name_bytes: size(2 * "material factors".len())?,
                upload_bytes: self.upload_bytes,
                edges: size(2)?,
                segments: size(2)?,
                readers: count,
            },
            1,
        )?;
        let selected = self.original.iter().map(|(handle, _)| *handle);
        let id = materials.upload_revisions(runtime, &mut pool, selected.clone())?;
        for handle in selected {
            materials.dirty.remove(&handle);
        }
        Ok(Some(id))
    }

    pub(crate) fn rollback(
        &mut self,
        materials: &mut Materials,
        runtime: &mut Runtime,
    ) -> Result<(), ExecutionError> {
        for (handle, entry) in self.original.drain(..) {
            materials.entries.insert(handle, entry);
            materials.dirty.insert(handle);
        }
        while materials.owned_uniforms.len() > self.uniform_start {
            materials
                .owned_uniforms
                .last_mut()
                .expect("staged uniform")
                .1
                .release(runtime)?;
            materials.owned_uniforms.pop();
        }
        Ok(())
    }
}

impl Materials {
    /// Prepare the immutable sampler combinations used by these material revisions.
    /// Call at creation or update when using a host-owned runtime.
    pub fn prepare_samplers(
        &self,
        runtime: &mut Runtime,
        selected: impl IntoIterator<Item = MaterialHandle>,
    ) -> Result<(), crate::AssetPrepareError> {
        let mut seen = [false; SamplerDescriptor::COUNT];
        let mut samplers = [SamplerDescriptor::LinearRepeat; SamplerDescriptor::COUNT];
        let mut count = 0;
        for handle in selected {
            self.get(handle)?.visit_samplers(|sampler| {
                if !std::mem::replace(&mut seen[sampler.index()], true) {
                    samplers[count] = sampler;
                    count += 1;
                }
            });
        }
        Ok(runtime.prepare_samplers(&samplers[..count])?)
    }

    /// Upload immutable argument blocks together at an asset-change boundary.
    /// Reserve one buffer per distinct revision, including overlap with old
    /// versions. Standard factors use 64 bytes and compiled blocks use their
    /// exact surface layout. Mutable graphs do not need a queued submission.
    pub fn prepare_gpu(
        &mut self,
        runtime: &mut sashiko_renderer_core::runtime::Runtime,
        pool: &mut sashiko_renderer_core::graph::GraphPool,
    ) -> Result<Option<sashiko_renderer_core::runtime::FrameId>, crate::AssetPrepareError> {
        if self.dirty.is_empty() {
            return Ok(None);
        }
        let dirty = std::mem::take(&mut self.dirty);
        match self.upload_revisions(runtime, pool, dirty.iter().copied()) {
            Ok(id) => Ok(Some(id)),
            Err(error) => {
                self.dirty = dirty;
                Err(error)
            }
        }
    }

    // Record exactly this selection. Do not mutate handles or the dirty set
    // until all GPU uploads in the transaction have been accepted.
    fn upload_revisions(
        &mut self,
        runtime: &mut Runtime,
        pool: &mut sashiko_renderer_core::graph::GraphPool,
        handles: impl Iterator<Item = MaterialHandle> + Clone,
    ) -> Result<sashiko_renderer_core::runtime::FrameId, crate::AssetPrepareError> {
        let mut graph = pool.begin()?;
        let mut pending = HashMap::new();
        for handle in handles.clone() {
            let entry = &self.entries[&handle];
            let MaterialInstance::Pbr(material) = entry.as_ref() else {
                unreachable!("dirty handles refer to immutable PBR revisions");
            };
            let bytes = material.upload_bytes().expect("dirty PBR revision");
            if let std::collections::hash_map::Entry::Vacant(slot) =
                pending.entry(Arc::as_ptr(entry))
            {
                let uniform = MaterialUniform::append_arguments(
                    &mut graph,
                    "material factors",
                    bytes,
                    bytes.len(),
                    material.mode,
                )?;
                uniform.export(&mut graph)?;
                slot.insert((entry.clone(), uniform));
            }
        }
        let submission = runtime.submit(&graph.compile()?)?;
        let mut replacements = HashMap::with_capacity(pending.len());
        for (key, (original, uniform)) in pending {
            let resident = uniform
                .accept(&submission)
                .expect("material exported by this submission");
            let MaterialInstance::Pbr(old) = original.as_ref() else {
                unreachable!()
            };
            let mut material = old.clone();
            let snapshot = Arc::new(resident.snapshot()?.clone());
            let lease = Arc::downgrade(&snapshot);
            let args = ResidentArguments {
                buffer: snapshot,
                uploaded_by: Some(submission.id()),
            };
            match &mut material.source {
                PbrSource::Special(s) => s.arguments = compiled::Arguments::Resident(args),
                PbrSource::Compiled(c) => c.arguments = compiled::Arguments::Resident(args),
                _ => unreachable!("dirty PBR revision"),
            }
            let revision = Arc::new(MaterialInstance::Pbr(material));
            self.owned_uniforms.push((lease, resident));
            replacements.insert(key, (original, revision));
        }
        for handle in handles {
            let slot = self
                .entries
                .get_mut(&handle)
                .expect("dirty material is registered");
            *slot = replacements[&Arc::as_ptr(slot)].1.clone();
        }
        Ok(submission.id())
    }

    /// At a maintenance boundary after submitting or discarding previously
    /// built Graphs, unregister obsolete uniform versions. Accepted GPU work
    /// retains its own leases. Removed handles with CPU snapshots stay live.
    pub fn collect_gpu(
        &mut self,
        runtime: &mut sashiko_renderer_core::runtime::Runtime,
    ) -> Result<(), sashiko_renderer_core::runtime::ExecutionError> {
        let mut i = 0;
        while i < self.owned_uniforms.len() {
            if self.owned_uniforms[i].0.strong_count() == 0 {
                self.owned_uniforms[i].1.release(runtime)?;
                drop(self.owned_uniforms.swap_remove(i));
            } else {
                i += 1;
            }
        }
        Ok(())
    }

    /// End the registry's lifetime after all unsubmitted consumers are returned.
    pub fn clear(
        &mut self,
        runtime: &mut sashiko_renderer_core::runtime::Runtime,
    ) -> Result<(), sashiko_renderer_core::runtime::ExecutionError> {
        self.dirty.clear();
        self.entries.clear();
        self.revisions.clear();
        while let Some((_, uniform)) = self.owned_uniforms.last_mut() {
            uniform.release(runtime)?;
            self.owned_uniforms.pop();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_material::{Coat, Material, Scalar, Scope};
    use std::num::NonZeroUsize;

    #[test]
    fn persistent_blocks_are_counted_once_and_only_queued_revisions_need_transfer_space() {
        let coat = |weight| {
            Material::dielectric()
                .coat(Coat::new().weight(weight))
                .compile()
                .unwrap()
        };
        let fixed = coat(Scalar::from(0.4));
        let mutable = coat(Scalar::parameter("wet", Scope::Instance, 0.4));
        let fixed = PbrMaterial::from_template(&fixed, &[]).unwrap();
        let mutable = PbrMaterial::from_template(&mutable, &[]).unwrap();
        let bytes = fixed.upload_size().unwrap();

        let mut reservations = MaterialReservations::default();
        reservations.include(&fixed).unwrap();
        reservations.include(&mutable).unwrap();
        reservations
            .additional(BTreeSet::from([bytes, 192]), 2)
            .unwrap();
        let mut plan = Preparation::new(NonZeroUsize::new(3).unwrap());
        assert_eq!(reservations.reserve(&mut plan, 0).unwrap(), bytes as u64);
        assert_eq!(plan.graph_requirements().passes, 1);
        assert_eq!(plan.graph_requirements().upload_bytes, bytes);
        let counts: BTreeMap<_, _> = plan
            .working_set()
            .resources
            .iter()
            .map(|resource| {
                let ResourceClass::Buffer { desc, count } = resource else {
                    panic!()
                };
                (desc.size as usize, *count)
            })
            .collect();
        assert_eq!(counts, BTreeMap::from([(bytes, 3), (192, 2)]));

        let mut replacement = MaterialReservations::default();
        replacement.include(&mutable).unwrap();
        let mut plan = Preparation::new(NonZeroUsize::new(3).unwrap());
        assert_eq!(replacement.reserve(&mut plan, 256).unwrap(), 256);
        assert!(plan.working_set().resources.is_empty());
        assert_eq!(plan.graph_requirements().passes, 0);
    }
}
