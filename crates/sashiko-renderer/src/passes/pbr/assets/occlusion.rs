//! Reviewed native kernels for the two camera visibility tests.
use super::{PbrShaderAssets, ShaderFormat};
use sashiko_renderer_core::{
    ImageFormat,
    graph::GraphError,
    program::{
        BindingLayout, BindingType as Kind, ComputeProgramDescriptor, DispatchContract,
        DispatchWorkgroups as Domain, ManagedProgram, ShaderStages, WHOLE_BINDING,
    },
};

pub(crate) const MODULES: [&str; 5] = [
    "occlusion_early.comp",
    "occlusion_retest.comp",
    "occlusion_pack.comp",
    "world_z.comp",
    "world_reduce.comp",
];
pub(crate) const GROUP: usize = 64;
pub(crate) const MAX_GROUPS: u32 = 65535;
pub(crate) const RECORD: usize = 32;
pub(crate) const RESULT: usize = 8;
pub(crate) const VIEW: usize = 80;

pub(crate) struct Programs {
    pub early: ManagedProgram,
    pub retest: ManagedProgram,
    pub pack: ManagedProgram,
    pub pyramid: [ManagedProgram; 2],
}

fn slot(binding: u32, kind: Kind, bytes: usize) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind,
        min_size: bytes as u64,
        stages: ShaderStages::COMPUTE,
    }
}

impl Programs {
    pub(crate) fn new(assets: &PbrShaderAssets) -> Result<Self, GraphError> {
        let import = |index: usize, local, slots: &[BindingLayout], workgroups| {
            let name = MODULES[index];
            let error = |e| GraphError::invalid_input(format!("{name}: {e}"));
            let sizes: Vec<_> = slots
                .iter()
                .map(|s| {
                    if index == 2 {
                        WHOLE_BINDING
                    } else {
                        s.min_size
                    }
                })
                .collect();
            let dispatch = DispatchContract {
                workgroups,
                bytes: &sizes,
            };
            let Some(library) = &assets.library else {
                return ManagedProgram::for_planning(local, slots, dispatch).map_err(error);
            };
            let format = library.stages.format();
            if format == ShaderFormat::Wgsl {
                return Err(GraphError::invalid_input(
                    "two-pass occlusion requires Vulkan or D3D12",
                ));
            }
            let bytes = (library.read)(name).map_err(GraphError::invalid_input)?;
            let mut shaders =
                crate::shader_assets::module(format, name, &bytes, &[]).map_err(error)?;
            if index == 2 && format == ShaderFormat::Dxil {
                shaders = shaders.with_d3d12_buffer_sizes::<5>(0);
            }
            // SAFETY: digest-pinned modules. Each culling group reads/writes
            // exactly 64 entries. Both mask words are initialized before the
            // first uniform barrier and read after the second. All texture
            // loads clamp to their actual views. Pack uses the five descriptor
            // lengths, not scene counts, to bound reads and cover both outputs
            // by disjoint 4096-thread strides. Source has at least one record.
            // The two world reductions clamp input edges and cover every texel.
            unsafe {
                ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                    entry: "main",
                    workgroup_size: local,
                    bindings: slots,
                    dispatch,
                    shaders,
                })
            }
            .map_err(error)
        };
        let test = |late: bool| {
            let mut slots = vec![
                slot(0, Kind::Uniform, VIEW),
                slot(1, Kind::StorageRead, GROUP * RECORD),
                slot(2, Kind::SampledImage, 0),
                slot(3, Kind::SampledImage, 0),
            ];
            if late {
                slots.push(slot(4, Kind::StorageRead, GROUP * RESULT));
            }
            slots.push(slot(5, Kind::StorageWrite, GROUP * RESULT));
            import(
                usize::from(late),
                [GROUP as u32, 1, 1],
                &slots,
                Domain::BufferGrid2d {
                    group: 0,
                    binding: 5,
                    read_bindings: if late { &[(0, 1), (0, 4)] } else { &[(0, 1)] },
                    max_workgroups: [MAX_GROUPS, 1],
                },
            )
        };
        let reduce = |index, kind| {
            import(
                index,
                [8, 8, 1],
                &[
                    slot(0, kind, 0),
                    BindingLayout {
                        group: 1,
                        ..slot(0, Kind::StorageImageWrite(ImageFormat::Rgba16Float), 0)
                    },
                ],
                Domain::Image2d {
                    group: 1,
                    binding: 0,
                },
            )
        };
        Ok(Self {
            early: test(false)?,
            retest: test(true)?,
            pack: import(
                2,
                [64, 1, 1],
                &[
                    slot(0, Kind::StorageRead, RESULT),
                    slot(1, Kind::StorageRead, 4),
                    slot(2, Kind::StorageRead, 96),
                    slot(3, Kind::StorageWrite, 96),
                    slot(4, Kind::StorageWrite, 4),
                ],
                Domain::Fixed([64, 1, 1]),
            )?,
            pyramid: [
                reduce(3, Kind::SampledDepth)?,
                reduce(4, Kind::SampledImage)?,
            ],
        })
    }
}
