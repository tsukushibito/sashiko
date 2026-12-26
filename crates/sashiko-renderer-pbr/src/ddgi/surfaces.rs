//! Dynamic hardware DDGI surface records. The registered world table and
//! the TLAS advance together on the same queue.
use super::*;
use crate::{
    PipelineResult,
    acceleration::{AccelerationStructureManager, TriangleLayout},
    core::{
        graph::{Binding, BindingResource, BufferDesc, ResourceKey},
        program::{
            BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract,
            DispatchWorkgroups, ShaderStages,
        },
        runtime::Runtime,
    },
    mesh::MeshStreams,
};

/// Borrow a managed DDGI plan only while adding passes. Graph dispatches
/// own their bindings, so dropping this scope never releases GPU work early.
pub struct DdgiFrame<'a> {
    plan: &'a mut PreparedDdgi,
    graph: u64,
    world: BufferHandle,
    history: crate::acceleration::HistoryUpdate<'a>,
    pub refreshed: bool,
}
impl DdgiFrame<'_> {
    pub fn world(&self) -> BufferHandle {
        self.world
    }
    pub fn resets_history(&self) -> bool {
        self.history.needs_reset()
    }

    fn check(&self, g: &Graph, b: DdgiBuffers) -> Result<(), GraphError> {
        if self.graph != g.graph_id() || b.world != self.world {
            return Err(GraphError::invalid_input(
                "DDGI requires this graph's bound world",
            ));
        }
        Ok(())
    }
    /// Update a fixed grid. Binding or sampling alone does not consume a reset.
    pub fn update(
        &mut self,
        g: &mut Graph,
        b: DdgiBuffers,
        mut lighting: DdgiLighting<'_>,
    ) -> Result<(), GraphError> {
        self.check(g, b)?;
        if self.resets_history() {
            lighting.frame = 0;
        }
        self.plan.update(g, b, lighting)?;
        self.history.recorded();
        Ok(())
    }
    /// Update a scrolling grid, optionally with adaptive convergence state.
    pub fn update_camera(
        &mut self,
        g: &mut Graph,
        b: DdgiBuffers,
        camera: DdgiCamera,
        lighting: DdgiLighting<'_>,
        observation: Option<DdgiObservation>,
    ) -> Result<(), GraphError> {
        self.check(g, b)?;
        self.plan.update_tracked(
            g,
            b,
            camera,
            lighting,
            Update {
                observation,
                reset_history: self.resets_history(),
                wet: None,
            },
        )?;
        self.history.recorded();
        Ok(())
    }
    pub fn sample(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        receivers: BufferHandle,
        samples: BufferHandle,
    ) -> Result<(), GraphError> {
        self.check(g, b)?;
        self.plan.sample(g, b, receivers, samples)
    }
    pub fn publish(
        &self,
        g: &mut Graph,
        b: DdgiBuffers,
        image: ImageHandle,
    ) -> Result<ImageView, GraphError> {
        self.check(g, b)?;
        self.plan.publish(g, b, image)
    }
}
impl Drop for DdgiFrame<'_> {
    fn drop(&mut self) {
        self.plan.clear_scene();
    }
}

pub struct DdgiSurfaces {
    layouts: Vec<TriangleLayout>,
    programs: Vec<ManagedProgram>,
    bytes: u64,
}
impl DdgiSurfaces {
    /// Compile the normal reconstruction variant for each prepared mesh class.
    #[allow(unsafe_code)]
    pub fn new(
        layouts: &[TriangleLayout],
        records: std::num::NonZeroU32,
    ) -> Result<Self, ShaderImportError> {
        let bytes = u64::from(records.get()) * 32;
        let mut programs = Vec::with_capacity(layouts.len());
        for m in layouts {
            let groups = m.triangles.div_ceil(64);
            let sizes = [
                u64::from(m.vertices) * u64::from(m.stride),
                u64::from(m.triangles) * 12,
                64,
                bytes,
            ];
            if groups == 0
                || groups > 65535
                || sizes.iter().any(|&v| v == 0 || v > u64::from(u32::MAX))
            {
                return Err(ShaderImportError::InvalidDescriptor("DDGI surface class"));
            }
            let bindings = std::array::from_fn::<_, 4, _>(|i| BindingLayout {
                group: 0,
                binding: i as u32,
                kind: if i == 3 {
                    BindingType::StorageReadWrite
                } else {
                    BindingType::StorageRead
                },
                min_size: sizes[i],
                stages: ShaderStages::COMPUTE,
            });
            // SAFETY: The reviewed kernel bounds vertex, triangle and surface
            // accesses by descriptor lengths. Each lane writes a unique record.
            programs.push(unsafe {
                ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                    entry: "main",
                    workgroup_size: [64, 1, 1],
                    bindings: &bindings,
                    dispatch: DispatchContract {
                        bytes: &sizes,
                        workgroups: DispatchWorkgroups::Fixed([groups, 1, 1]),
                    },
                    shaders: kernels::binaries("as-surfaces"),
                })?
            });
        }
        Ok(Self {
            layouts: layouts.to_vec(),
            programs,
            bytes,
        })
    }
    pub fn programs(&self) -> &[ManagedProgram] {
        &self.programs
    }
    /// Register one private world table per independently updated volume.
    pub fn register(
        &self,
        rt: &mut Runtime,
        manager: &mut AccelerationStructureManager,
    ) -> PipelineResult<ResourceKey> {
        let key = rt.register_buffer("DDGI world", BufferDesc { size: self.bytes })?;
        manager.register_consumer(key);
        Ok(key)
    }
    pub fn release(
        &self,
        rt: &mut Runtime,
        manager: &mut AccelerationStructureManager,
        key: ResourceKey,
    ) -> PipelineResult<()> {
        manager.release_consumer(rt, key)
    }
    /// Bind with the same streams as [`AccelerationStructureManager::record`]. Use the returned
    /// frame for this graph's update and samples. The manager accepts or
    /// cancels the table's new content version with the AS generation.
    /// Call scene.invalidate() for material edits before recording the graph.
    /// Different orientations require distinct record ranges.
    pub fn bind<'a>(
        &self,
        g: &mut Graph,
        as_manager: &'a mut AccelerationStructureManager,
        ddgi: &'a mut PreparedDdgi,
        snapshot: &crate::core::graph::ImportBuffer,
        materials: &[[u8; 32]],
        streams: MeshStreams<'_>,
    ) -> PipelineResult<DdgiFrame<'a>> {
        let selected = as_manager.select(g, snapshot.key())?;
        let binding = selected.view.binding();
        if u64::from(binding.primitive_count().get()) * 32 != self.bytes
            || materials.len() as u64 * 32 != self.bytes
        {
            return Err("DDGI record count differs from the AS layout".into());
        }
        let world = g.import_buffer("DDGI world", snapshot)?;
        if selected.refresh {
            g.upload_buffer("DDGI material records", world, 0, materials.as_flattened())?;
            for i in 0..as_manager.surface_count() {
                let Some((key, p)) = as_manager.surface(i) else {
                    continue;
                };
                let layout = streams.meshes().ray_layout(key.mesh, key.pose.is_some())?;
                let index = self
                    .layouts
                    .iter()
                    .position(|&l| l == layout)
                    .ok_or("unprepared DDGI geometry")?;
                let mesh = as_manager.surface_mesh(g, streams, p)?;
                let mut data = [[0; 4]; 16];
                for (dst, v) in data.iter_mut().zip(p.transform.into_iter().flatten()) {
                    *dst = v.to_le_bytes()
                }
                data[12] = (layout.stride / 4).to_le_bytes();
                data[13] = p.record_offset.to_le_bytes();
                let config = g.buffer("DDGI placement transform", BufferDesc { size: 64 })?;
                g.upload_buffer("DDGI placement transform", config, 0, data.as_flattened())?;
                let program = &self.programs[index];
                let handles = [mesh.vertices, mesh.indices, config, world];
                let inputs = std::array::from_fn::<_, 4, _>(|j| Binding {
                    group: 0,
                    binding: j as u32,
                    resource: BindingResource::Buffer {
                        buffer: handles[j],
                        offset: 0,
                        size: program.bindings()[j].min_size,
                    },
                });
                g.dispatch("DDGI world normals", program, &inputs)?;
            }
            g.export_buffer(world)?;
        }
        ddgi.set_scene(&binding)?;
        Ok(DdgiFrame {
            plan: ddgi,
            world,
            refreshed: selected.refresh,
            graph: g.graph_id(),
            history: as_manager.stage_consumer(selected),
        })
    }
}
