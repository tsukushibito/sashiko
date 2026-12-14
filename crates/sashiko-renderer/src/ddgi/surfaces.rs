//! Dynamic hardware DDGI surface records. The registered world table and
//! the TLAS advance together on the same queue.
use super::*;
use crate::{
    acceleration::{AccelerationStructureManager, TriangleLayout},
    core::{
        graph::{Binding, BindingResource, BufferDesc, ResourceKey},
        program::{
            BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract,
            DispatchWorkgroups, ShaderStages,
        },
        runtime::Runtime,
    },
    pipeline::{PipelineResult, SceneInput},
};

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
    pub fn register(&self, rt: &mut Runtime) -> PipelineResult<ResourceKey> {
        Ok(rt.register_buffer("DDGI world", BufferDesc { size: self.bytes })?)
    }
    /// Call immediately after manager.record[_view] with the same geometry.
    /// The caller owns the table registration. Use the returned world handle
    /// for all DDGI passes. The update in this graph resets history on change.
    /// Call scene.invalidate() for material edits before recording the graph.
    /// Different orientations require distinct record ranges.
    pub fn bind(
        &self,
        g: &mut Graph,
        as_manager: &mut AccelerationStructureManager,
        ddgi: &mut PreparedDdgi,
        snapshot: &crate::core::graph::ImportBuffer,
        materials: &[[u8; 32]],
        scene: SceneInput<'_>,
    ) -> PipelineResult<(BufferHandle, bool)> {
        let (view, changed) = as_manager.selected(g)?;
        let binding = view.binding();
        if u64::from(binding.primitive_count().get()) * 32 != self.bytes
            || materials.len() as u64 * 32 != self.bytes
        {
            return Err("DDGI record count differs from the AS layout".into());
        }
        ddgi.set_scene(&binding)?;
        let world = g.import_buffer("DDGI world", snapshot)?;
        if changed {
            g.upload_buffer("DDGI material records", world, 0, materials.as_flattened())?;
            for i in 0..as_manager.surface_count() {
                let Some((key, p)) = as_manager.surface(i) else {
                    continue;
                };
                let layout = scene.meshes.ray_layout(key.mesh, key.pose.is_some())?;
                let index = self
                    .layouts
                    .iter()
                    .position(|&l| l == layout)
                    .ok_or("unprepared DDGI geometry")?;
                let mesh = as_manager.geometry(g, scene.meshes, scene.poses.map(|_| scene), key)?;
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
        ddgi.reset_graph = changed.then_some(g.graph_id());
        Ok((world, changed))
    }
}
