use super::*;
use crate::core::{ImageFormat, program::*};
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

impl VfxPrograms {
    pub const MODULES: [&'static str; 5] = [
        "vfx_reset.comp",
        "vfx_sim.comp",
        "vfx.vert",
        "vfx.frag",
        "vfx_overlay.frag",
    ];

    /// Import the reviewed shader bundle. Work capacity is reserved separately
    /// for the world and for each screen layer to be drawn in the same frame.
    pub fn import<E: From<ShaderImportError>>(
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
        world: Option<VfxCapacity>,
        overlays: &[VfxCapacity],
    ) -> Result<Self, E> {
        let [reset, sim, vertex, world_frag, ui_frag] = Self::MODULES;
        let reset_bytes = read(reset)?;
        let sim_bytes = read(sim)?;
        let vertex_bytes = read(vertex)?;
        let world_bytes = read(world_frag)?;
        let ui_bytes = read(ui_frag)?;
        use BindingType::*;
        use ShaderStages as S;
        // SAFETY: pinned kernel writes one word per lane of 385 groups of
        // 64. The dispatch covers all six lists and 64 padded counters.
        let reset = unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: [64, 1, 1],
                bindings: &[slot(0, StorageWrite, LIST, S::COMPUTE)],
                dispatch: DispatchContract {
                    workgroups: DispatchWorkgroups::Fixed([(LIST / 256) as u32, 1, 1]),
                    bytes: &[LIST],
                },
                shaders: shader_assets::module(format, reset, &reset_bytes, &[])?,
            })
        }?;
        // SAFETY: pinned 64x64 invocations initialize all 4096 particle
        // records. Lookup is clamped to 128 runs. At most one atomic
        // reservation per lane in one of six separate lists. Even arbitrary
        // initial counters produce distinct indices modulo 4096.
        let sim = unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: [64, 1, 1],
                bindings: &[
                    slot(0, Uniform, CAMERA, S::COMPUTE),
                    slot(1, StorageRead, RUNS, S::COMPUTE),
                    slot(2, StorageWrite, DATA, S::COMPUTE),
                    slot(3, StorageReadWrite, LIST, S::COMPUTE),
                ],
                dispatch: DispatchContract {
                    workgroups: DispatchWorkgroups::Fixed([64, 1, 1]),
                    bytes: &[CAMERA, RUNS, DATA, LIST],
                },
                shaders: shader_assets::module(format, sim, &sim_bytes, &[])?,
            })
        }?;
        let layout = [
            slot(0, Uniform, CAMERA, S::VERTEX.union(S::FRAGMENT)),
            slot(1, StorageRead, DATA, S::VERTEX),
            slot(2, StorageRead, LIST, S::VERTEX),
            slot(3, SampledImage, 0, S::FRAGMENT),
            slot(4, SampledDepth, 0, S::FRAGMENT),
        ];
        let mut ui = layout;
        ui[0].stages = S::VERTEX;
        let raster = |screen: bool, blend| {
            let (name, bytes) = if screen {
                (ui_frag, &ui_bytes)
            } else {
                (world_frag, &world_bytes)
            };
            let shaders =
                shader_assets::raster(format, (vertex, name), &vertex_bytes, bytes, None, &[])?;
            // SAFETY: reviewed vertex uses one float3 attribute, clamps
            // bucket and masks instance and list indices. Both fragments
            // bound all loads to the dimensions of their respective views.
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
                        size: 0,
                        stages: S::EMPTY,
                    },
                    color_outputs: &[ImageFormat::Rgba16Float],
                    bindings: if screen { &ui[..4] } else { &layout },
                    binding_bytes: &[CAMERA, DATA, LIST, 0, 0][..if screen { 4 } else { 5 }],
                    sampling_pairs: &[],
                    blend,
                    depth: DepthState::Disabled,
                    shaders,
                })
            }
        };
        let pair = |screen| -> Result<_, ShaderImportError> {
            Ok([
                raster(screen, BlendState::PremultipliedAlpha)?,
                raster(screen, BlendState::Additive)?,
            ])
        };
        Ok(Self {
            reset,
            sim,
            world: pair(false)?,
            screen: pair(true)?,
            world_pages: world.map_or(0, pages),
            overlay_pages: overlays.iter().copied().map(pages).collect(),
        })
    }
}
