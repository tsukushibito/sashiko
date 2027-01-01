use super::*;
use crate::shader_assets::ShaderFormat;
use sashiko_renderer_core::graph::{Binding, BindingResource};
use sashiko_renderer_core::program::{
    BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
    ManagedProgram, ShaderBinaries, ShaderImportError, ShaderStages,
};

const THREADS: usize = 64;
const MAX_GROUPS: u32 = 65_535;
const MAX_JOINTS: usize = 128;
const VERTEX_BYTES: usize = SurfaceVertex::STRIDE as usize;
const WIDE_BYTES: usize = SurfaceVertex::UV1_STRIDE as usize;
const WEIGHTS_OFFSET: usize = VERTEX_BYTES + 8;
const INPUT_BYTES: usize = WEIGHTS_OFFSET + 16;
pub(super) const PALETTE_BYTES: usize = MAX_JOINTS * 96;
const PALETTE: &str = "skin palette";
const UPLOAD_PALETTE: &str = "upload skin palette";
const DISPATCH: &str = "compute skin vertices";

/// Prepared model-space linear blend skinning for host RenderGraphs.
/// The bind stream is immutable across poses. Upload it once, then pass its
/// imported buffer to each evaluation. Draws use the original mesh indices.
#[derive(Clone)]
pub struct PreparedComputeSkin {
    program: ComputeSkinProgram,
    bind: Arc<[u8]>,
    groups: u32,
    joints: usize,
}

impl MeshData {
    /// Select resident compute skinning for pose instances of this mesh.
    pub fn with_compute_skin(mut self, program: &ComputeSkinProgram) -> Result<Self, GraphError> {
        if let Some((prepared, _)) = self
            .skin
            .as_mut()
            .and_then(Arc::get_mut)
            .and_then(|skin| skin.compute.as_mut())
        {
            program.check_stride(self.geometry.vertex_stride())?;
            prepared.program = program.clone();
            return Ok(self);
        }
        let prepared = self.prepare_compute_skin(program)?;
        self.geometry = self.geometry.with_storage(Arc::clone(&prepared.bind))?;
        let skin =
            Arc::get_mut(self.skin.as_mut().expect("prepared skin")).expect("owned mesh data");
        skin.compute = Some((prepared, JointBounds::from_skin(skin)));
        skin.vertices = Vec::new();
        skin.uv1 = Box::default();
        Ok(self)
    }

    /// Pack normalized skin weights and surface vertices for the compute pass.
    /// This shader supports up to 128 joints and 65,535 groups of 64 vertices.
    pub fn prepare_compute_skin(
        &self,
        program: &ComputeSkinProgram,
    ) -> Result<PreparedComputeSkin, GraphError> {
        program.check_stride(self.geometry.vertex_stride())?;
        let skin = self
            .skin
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("mesh has no skin"))?;
        if let Some((prepared, _)) = &skin.compute {
            return Ok(PreparedComputeSkin {
                program: program.clone(),
                ..prepared.clone()
            });
        }
        let groups = skin.vertices.len().div_ceil(THREADS);
        if skin.joints > MAX_JOINTS || groups > MAX_GROUPS as usize {
            return Err(GraphError::invalid_input(
                "skin exceeds compute shader capacity",
            ));
        }
        let input = program.stride + 24;
        let mut bind = vec![0; groups * THREADS * input];
        for (i, (record, (vertex, influence))) in
            bind.chunks_exact_mut(input).zip(&skin.vertices).enumerate()
        {
            record[..VERTEX_BYTES].copy_from_slice(&vertex.encode());
            record[VERTEX_BYTES..WEIGHTS_OFFSET]
                .copy_from_slice(influence.joints.map(u16::to_le_bytes).as_flattened());
            record[WEIGHTS_OFFSET..INPUT_BYTES]
                .copy_from_slice(influence.weights.map(f32::to_le_bytes).as_flattened());
            if let Some(uv) = skin.uv1.get(i) {
                record[INPUT_BYTES..].copy_from_slice(uv.map(f32::to_le_bytes).as_flattened());
            }
        }
        Ok(PreparedComputeSkin {
            program: program.clone(),
            bind: bind.into(),
            groups: groups as u32,
            joints: skin.joints,
        })
    }
}

impl PreparedComputeSkin {
    pub fn bind_bytes(&self) -> &[u8] {
        &self.bind
    }

    pub(super) fn output_desc(&self) -> BufferDesc {
        BufferDesc {
            size: u64::from(self.groups) * (THREADS * self.program.stride) as u64,
        }
    }

    /// Reserve one palette upload, dispatch, and vertex output per in-flight frame.
    /// The caller reserves the bind stream, its import and the consuming passes.
    pub fn reserve_pose(&self, prep: &mut Preparation) -> Result<(), GraphError> {
        prep.reserve_buffer(self.output_desc(), 1)?;
        prep.reserve_buffer(
            BufferDesc {
                size: PALETTE_BYTES as u64,
            },
            1,
        )?;
        prep.reserve_dispatch(DISPATCH, &self.program.kernel)?;
        prep.add_graph_requirements(GraphRequirements {
            resources: 2,
            passes: 1,
            accesses: 1,
            upload_bytes: PALETTE_BYTES,
            name_bytes: PALETTE.len() + UPLOAD_PALETTE.len() + STREAM.len(),
            ..Default::default()
        })
    }

    /// Write a model-space surface vertex stream. Reuse the returned handle for
    /// every view and pass that uses this mesh and palette in the same graph.
    /// Supply a bind buffer initialized from this skin's `bind_bytes()`.
    /// Discard the partially built graph if a declaration fails.
    pub fn add_pose(
        &self,
        graph: &mut Graph,
        bind: BufferHandle,
        palette: &[Transform],
    ) -> Result<BufferHandle, GraphError> {
        if palette.len() != self.joints || graph.buffer_desc(bind)?.size < self.bind.len() as u64 {
            return Err(GraphError::invalid_input("incompatible compute skin input"));
        }
        let mut bytes = [0; PALETTE_BYTES];
        for (dest, joint) in bytes.as_chunks_mut::<96>().0.iter_mut().zip(palette) {
            *dest = joint.encode();
        }
        let transforms = graph.buffer(
            PALETTE,
            BufferDesc {
                size: PALETTE_BYTES as u64,
            },
        )?;
        graph.upload_buffer(UPLOAD_PALETTE, transforms, 0, &bytes)?;
        let output = graph.buffer(STREAM, self.output_desc())?;
        let binding = |binding, buffer, size| Binding {
            binding,
            group: 0,
            resource: BindingResource::Buffer {
                buffer,
                offset: 0,
                size,
            },
        };
        graph.dispatch_buffer_grid(
            DISPATCH,
            &self.program.kernel,
            &[
                binding(0, transforms, PALETTE_BYTES as u64),
                binding(1, bind, self.bind.len() as u64),
                binding(2, output, self.output_desc().size),
            ],
            [self.groups, 1],
        )?;
        Ok(output)
    }
}

const fn layout(binding: u32, kind: BindingType, min_size: usize) -> BindingLayout {
    BindingLayout {
        binding,
        group: 0,
        stages: ShaderStages::COMPUTE,
        kind,
        min_size: min_size as u64,
    }
}

/// The reviewed skinning kernel imported once for the application's active backend.
#[derive(Clone)]
pub struct ComputeSkinProgram {
    kernel: ManagedProgram,
    stride: usize,
}

#[allow(unsafe_code)]
impl ComputeSkinProgram {
    pub const MODULE: &str = "skin.comp";

    pub const UV1_MODULE: &str = "skin_uv1.comp";
    const LAYOUT: ComputeProgramDescriptor<'static> =
        Self::descriptor::<INPUT_BYTES, VERTEX_BYTES>();
    const WIDE: ComputeProgramDescriptor<'static> =
        Self::descriptor::<{ WIDE_BYTES + 24 }, WIDE_BYTES>();

    fn check_stride(&self, stride: u32) -> Result<(), GraphError> {
        if self.stride != stride as usize {
            return Err(GraphError::invalid_input(
                "compute kernel does not match skin layout",
            ));
        }
        Ok(())
    }

    const fn descriptor<const INPUT: usize, const OUTPUT: usize>()
    -> ComputeProgramDescriptor<'static> {
        const {
            ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: [THREADS as u32, 1, 1],
                bindings: &[
                    layout(0, BindingType::Uniform, PALETTE_BYTES),
                    layout(1, BindingType::StorageRead, THREADS * INPUT),
                    layout(2, BindingType::StorageWrite, THREADS * OUTPUT),
                ],
                dispatch: DispatchContract {
                    workgroups: DispatchWorkgroups::BufferGrid2d {
                        group: 0,
                        binding: 2,
                        read_bindings: &[(0, 1)],
                        max_workgroups: [MAX_GROUPS, 1],
                    },
                    bytes: &[
                        PALETTE_BYTES as u64,
                        (THREADS * INPUT) as u64,
                        (THREADS * OUTPUT) as u64,
                    ],
                },
                shaders: ShaderBinaries::metadata_only(),
            }
        }
    }
    pub fn import(format: ShaderFormat, bytes: &[u8]) -> Result<Self, ShaderImportError> {
        Self::load(format, bytes, false)
    }

    pub fn import_uv1(format: ShaderFormat, bytes: &[u8]) -> Result<Self, ShaderImportError> {
        Self::load(format, bytes, true)
    }

    fn load(format: ShaderFormat, bytes: &[u8], uv1: bool) -> Result<Self, ShaderImportError> {
        let (name, layout, stride) = if uv1 {
            (Self::UV1_MODULE, Self::WIDE, WIDE_BYTES)
        } else {
            (Self::MODULE, Self::LAYOUT, VERTEX_BYTES)
        };
        let shaders = crate::shader_assets::module(format, name, bytes, &[])?;
        // SAFETY: Reviewed lanes read 72 and write 48 bytes, or read 80
        // and write 56 including the UV1 pair. Both write padding lanes,
        // mask joint indices to 7 bits and fit the bounded grid in u32.
        unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                shaders,
                ..layout
            })
            .map(|program| Self {
                kernel: program,
                stride,
            })
        }
    }

    pub const fn metadata_uv1() -> Self {
        Self {
            // SAFETY: The layout contains no executable bytes.
            kernel: unsafe { ManagedProgram::from_trusted_descriptor(&Self::WIDE) },
            stride: WIDE_BYTES,
        }
    }

    /// Plan and inspect a CPU graph without loading executable shaders.
    pub const fn metadata() -> Self {
        Self {
            // SAFETY: The layout contains no executable bytes.
            kernel: unsafe { ManagedProgram::from_trusted_descriptor(&Self::LAYOUT) },
            stride: VERTEX_BYTES,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uv1_extends_the_bind_record_and_requires_its_own_kernel() {
        let v = SurfaceVertex::new([0.; 3], [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap();
        let weights = [JointWeights {
            joints: [0; 4],
            weights: [1.; 4],
        }; 3];
        let uv = [[0., 1.], [0.25, 0.75], [1., 0.]];
        let narrow = MeshData::skinned_surface(&[v; 3], &[0, 1, 2], 1, &weights).unwrap();
        let wide = MeshData::skinned_surface_uv1(&[v; 3], &uv, &[0, 1, 2], 1, &weights).unwrap();
        let a = ComputeSkinProgram::metadata();
        let b = ComputeSkinProgram::metadata_uv1();
        assert!(narrow.prepare_compute_skin(&b).is_err());
        assert!(wide.prepare_compute_skin(&a).is_err());
        let original = narrow.prepare_compute_skin(&a).unwrap();
        let extended = wide.prepare_compute_skin(&b).unwrap();
        assert_eq!(original.output_desc().size, 64 * 48);
        assert_eq!(extended.output_desc().size, 64 * 56);
        assert_eq!(extended.bind_bytes().len(), 64 * 80);
        for ((plain, record), chart) in original
            .bind_bytes()
            .as_chunks::<72>()
            .0
            .iter()
            .zip(extended.bind_bytes().as_chunks::<80>().0)
            .zip(uv)
        {
            assert_eq!(plain, &record[..72]);
            assert_eq!(&record[72..], chart.map(f32::to_le_bytes).as_flattened());
        }
        assert!(extended.bind_bytes()[3 * 80..].iter().all(|&b| b == 0));
        assert!(
            wide.with_compute_skin(&b)
                .unwrap()
                .with_compute_skin(&a)
                .is_err()
        );
    }

    #[test]
    fn shader_limits_apply_only_to_compute_skins() {
        let vertex = SurfaceVertex::new([0.; 3], [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap();
        let mesh = |joint_count| {
            let weights = JointWeights {
                joints: [joint_count as u16 - 1; 4],
                weights: [1.; 4],
            };
            MeshData::skinned_surface(&[vertex; 3], &[0, 1, 2], joint_count, &[weights; 3]).unwrap()
        };
        let program = ComputeSkinProgram::metadata();
        assert!(mesh(MAX_JOINTS + 1).prepare_compute_skin(&program).is_err());
        let skin = mesh(MAX_JOINTS).prepare_compute_skin(&program).unwrap();
        assert_eq!(skin.bind_bytes().len(), THREADS * INPUT_BYTES);
        let mut pool = sashiko_renderer_core::graph::GraphPool::new(Default::default(), 1).unwrap();
        let mut graph = pool.begin().unwrap();
        let bind = graph.buffer("undersized", BufferDesc { size: 4 }).unwrap();
        assert!(
            skin.add_pose(&mut graph, bind, &[Transform::IDENTITY; MAX_JOINTS])
                .is_err()
        );
        let bind = graph
            .buffer(
                "bind",
                BufferDesc {
                    size: skin.bind_bytes().len() as u64,
                },
            )
            .unwrap();
        assert!(skin.add_pose(&mut graph, bind, &[]).is_err());
    }
}
