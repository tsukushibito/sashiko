use super::{WorldPrograms, layout::*, visibility::levels};
use crate::core::{ImageFormat, program::*};
use crate::core::{
    capacity::{GraphRequirements, Preparation},
    graph::*,
};
use crate::shader_assets::{self, ShaderFormat};

const fn slot(binding: u32, kind: BindingType, size: u64, stages: ShaderStages) -> BindingLayout {
    BindingLayout {
        group: 0,
        binding,
        kind,
        min_size: size,
        stages,
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum WorldPass {
    Color,
    Motion,
    Visibility,
}

impl WorldPrograms {
    pub(crate) const ID_MODULES: (&'static str, &'static str) =
        ("world_visibility.vert", "world_visibility.frag");
    pub const MOTION_MODULES: (&str, &str) = ("world_motion.vert", "world_motion.frag");

    pub const MODULES: [&'static str; 9] = [
        "world_init.comp",
        "world_patch.comp",
        "world_reset.comp",
        "world_cull.comp",
        "world_occlusion.comp",
        "world_z.comp",
        "world_reduce.comp",
        "world.vert",
        "world.frag",
    ];

    /// Load exactly the reviewed kernels. Each view reserves one 4096-slot page.
    pub fn import<E: From<ShaderImportError>>(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        use BindingType::*;
        use ShaderStages as S;
        let names = Self::MODULES;
        let mut compute =
            |i: usize, bindings: &[BindingLayout], groups: u32| -> Result<ManagedProgram, E> {
                let name = names[i];
                let bytes = read(name)?;
                let shaders = shader_assets::module(format, name, &bytes, &[])?;
                let sizes: Vec<_> = bindings.iter().map(|b| b.min_size).collect();
                let (workgroup_size, workgroups) = if groups == 0 {
                    (
                        [8, 8, 1],
                        DispatchWorkgroups::Image2d {
                            group: 1,
                            binding: 0,
                        },
                    )
                } else {
                    (
                        [GROUP_SIZE as u32, 1, 1],
                        DispatchWorkgroups::Fixed([groups, 1, 1]),
                    )
                };
                // SAFETY: private call sites below pair digest-pinned kernels with their exact
                // bounded dispatch. Init/patch write disjoint lanes (block masked to 0..15).
                // Each cull lane owns its history and appends at most once per bin. Atomic
                // tickets modulo 4096 remain distinct even across u32 wrap. Depth reductions
                // guard output tails and clamp every source coordinate to the bound view.
                Ok(unsafe {
                    ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                        entry: "main",
                        workgroup_size,
                        bindings,
                        dispatch: DispatchContract {
                            workgroups,
                            bytes: &sizes,
                        },
                        shaders,
                    })
                }?)
            };
        let c = |b, k, s| slot(b, k, s, S::COMPUTE);
        let init = compute(
            0,
            &[c(1, StorageRead, DATA), c(2, StorageWrite, DATA)],
            GROUPS,
        )?;
        let patch = compute(
            1,
            &[
                c(1, StorageRead, BLOCK),
                c(2, StorageReadWrite, DATA),
                c(3, Uniform, 16),
            ],
            (BLOCK_SIZE / GROUP_SIZE) as u32,
        )?;
        let reset = compute(
            2,
            &[c(0, StorageWrite, LIST)],
            (LIST as usize / (GROUP_SIZE * size_of::<u32>())) as u32,
        )?;
        let slots = [
            c(0, Uniform, CAMERA),
            c(1, StorageRead, DATA),
            c(2, StorageReadWrite, LIST),
            c(3, StorageReadWrite, HISTORY),
            c(4, SampledImage, 0),
        ];
        let cull = compute(3, &slots[..4], GROUPS)?;
        let occlude = compute(4, &slots, GROUPS)?;
        let dst = BindingLayout {
            group: 1,
            ..c(0, StorageImageWrite(ImageFormat::Rgba16Float), 0)
        };
        let z = compute(5, &[c(0, SampledDepth, 0), dst], 0)?;
        let reduce = compute(6, &[c(0, SampledImage, 0), dst], 0)?;
        let vert = read(names[7])?;
        let frag = read(names[8])?;
        let draw = Self::raster(format, &vert, &frag, WorldPass::Color)?;
        Ok(Self {
            init,
            patch,
            reset,
            cull,
            occlude,
            z,
            reduce,
            draw,
            motion: None,
        })
    }

    /// Add a depth-equal velocity pass for wind and camera-facing cards.
    /// Uses the same classified instances and opaque indirect arguments as
    /// the color pass. Replacement blocks have no valid previous motion.
    pub fn with_motion(
        mut self,
        format: ShaderFormat,
        vertex: &[u8],
        fragment: &[u8],
    ) -> Result<Self, ShaderImportError> {
        self.motion = Some(Self::raster(format, vertex, fragment, WorldPass::Motion)?);
        Ok(self)
    }

    pub(crate) fn visibility(
        format: ShaderFormat,
        vertex: &[u8],
        fragment: &[u8],
    ) -> Result<ManagedRasterProgram, ShaderImportError> {
        Self::raster(format, vertex, fragment, WorldPass::Visibility)
    }
    fn raster(
        format: ShaderFormat,
        vertex: &[u8],
        fragment: &[u8],
        pass: WorldPass,
    ) -> Result<ManagedRasterProgram, ShaderImportError> {
        use BindingType::*;
        use ShaderStages as S;
        let motion = pass == WorldPass::Motion;
        let ids = pass == WorldPass::Visibility;
        let names = if ids {
            Self::ID_MODULES
        } else if motion {
            Self::MOTION_MODULES
        } else {
            (Self::MODULES[7], Self::MODULES[8])
        };
        let inline = (ids || motion).then_some(D3D12InlineConstantBinding {
            register: 7,
            space: 0,
        });
        let shaders = shader_assets::raster(format, names, vertex, fragment, inline, &[])?;
        // SAFETY: the reviewed VS reads one float3. Bin, instance and resident
        // slot indices are masked independently. The velocity variant reads
        // exactly 20 inline words and only writes at matching scene depth.
        // The ID pass adds one group word and writes two integer components.
        unsafe {
            ManagedRasterProgram::from_trusted_owned_descriptor(RasterProgramDescriptor {
                entry: "main",
                vertex_stride: 12,
                secondary_vertex_stride: 0,
                vertex_attributes: &[VertexAttribute {
                    stream: 0,
                    location: 0,
                    offset: 0,
                    format: VertexFormat::Float32x3,
                }],
                parameters: RasterParameterLayout {
                    size: if motion {
                        80
                    } else if ids {
                        4
                    } else {
                        0
                    },
                    stages: if motion || ids { S::VERTEX } else { S::EMPTY },
                },
                color_outputs: if ids {
                    &[ImageFormat::Rg32Uint]
                } else {
                    &[ImageFormat::Rgba16Float]
                },
                bindings: &[
                    slot(0, Uniform, CAMERA, S::VERTEX),
                    slot(1, StorageRead, DATA, S::VERTEX),
                    slot(2, StorageRead, LIST, S::VERTEX),
                ],
                binding_bytes: &[CAMERA, DATA, LIST],
                sampling_pairs: &[],
                blend: BlendState::Replace,
                depth: DepthState::Required {
                    compare: if motion {
                        CompareOp::Equal
                    } else {
                        CompareOp::Less
                    },
                    write: !motion,
                    require_load: true,
                },
                shaders,
            })
        }
    }
}

impl WorldPrograms {
    pub(crate) fn reserve(
        &self,
        p: &mut Preparation,
        extent: [u32; 2],
        samples: SampleCount,
    ) -> Result<(), GraphError> {
        if samples != SampleCount::X1 {
            return Err(GraphError::invalid_input(
                "world cover requires single-sample depth",
            ));
        }
        for desc in levels(extent) {
            p.reserve_transient_image(PASS, desc)?;
        }
        let [templates, commands] = IndexedInstanceBatch::required_buffers(BINS)?;
        for size in [
            VERTICES,
            INDICES,
            CAMERA,
            DATA,
            DATA,
            LIST,
            HISTORY,
            BLOCK,
            16,
            templates.size,
            commands.size,
        ] {
            p.reserve_buffer(BufferDesc { size }, 1)?;
        }
        for _ in 1..PATCH_LIMIT {
            p.reserve_buffer(BufferDesc { size: BLOCK }, 1)?;
            p.reserve_buffer(BufferDesc { size: 16 }, 1)?;
            p.reserve_dispatch(PASS, &self.patch)?;
            p.add_graph_requirements(GraphRequirements {
                resources: 2,
                passes: 2,
                accesses: 2,
                name_bytes: 4 * PASS.len(),
                ..Default::default()
            })?;
        }
        p.add_graph_requirements(GraphRequirements::imports(PASS, 2, 1)?)?;
        p.add_graph_requirements(GraphRequirements {
            resources: 11,
            passes: 8,
            accesses: 9,
            upload_bytes: (CAMERA + VERTICES + INDICES + DATA + LIST + HISTORY + templates.size)
                as usize,
            name_bytes: 512,
            ..Default::default()
        })?;
        for program in [
            &self.init,
            &self.patch,
            &self.z,
            &self.reduce,
            &self.reset,
            &self.cull,
            &self.occlude,
            &ManagedProgram::indexed_indirect_encoder(),
        ] {
            p.reserve_dispatch(PASS, program)?;
        }
        for program in std::iter::once(&self.draw).chain(&self.motion) {
            p.reserve_raster_pass(PASS, SampleCount::X1, |pass| {
                pass.attachment()?;
                pass.attachment()?;
                pass.indirect_batches(program, BINS)
            })?;
        }
        Ok(())
    }
}
