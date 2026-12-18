//! Trusted kernels and their resource budgets. The same layouts are used on
//! Vulkan and D3D12. All allocations here take place during preparation.
use super::*;
use crate::passes::virtual_shadow;
use sashiko_renderer_core::{
    ImageFormat,
    program::{
        BindingLayout, BindingType, ComputeProgramDescriptor, DispatchContract, DispatchWorkgroups,
        ShaderStages,
    },
};

#[derive(Clone)]
pub struct FroxelPrograms {
    pub(super) settings: FroxelSettings,
    pub(super) depth: ManagedProgram,
    pub(super) inject: ManagedProgram,
    pub(super) integrate: ManagedProgram,
    pub(super) composite: ManagedProgram,
    pub(super) pages: Option<[ManagedProgram; 2]>,
}

impl FroxelPrograms {
    fn kernels(settings: FroxelSettings) -> ([Kernel; 4], Option<[Kernel; 2]>) {
        (
            [
                Kernel::Depth,
                Kernel::Inject,
                Kernel::Integrate(settings.quality),
                Kernel::Composite,
            ],
            (settings.page_budget > 0).then_some([Kernel::Demand, Kernel::Budget]),
        )
    }

    #[cfg(feature = "shader-inventory")]
    pub fn modules(settings: FroxelSettings) -> impl Iterator<Item = &'static str> {
        let (base, pages) = Self::kernels(settings);
        base.into_iter()
            .chain(pages.into_iter().flatten())
            .map(Kernel::module)
    }

    /// Load the standard volume kernels. A zero extra page budget skips the
    /// two VSM kernels and still permits sampling surface-requested pages.
    pub fn import<E: From<ShaderImportError>>(
        settings: FroxelSettings,
        format: ShaderFormat,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        let ([depth, inject, integrate, composite], pages) = Self::kernels(settings);
        let mut load =
            |k: Kernel| -> Result<ManagedProgram, E> { Ok(k.import(format, &read(k.module())?)?) };
        Ok(Self {
            settings,
            depth: load(depth)?,
            inject: load(inject)?,
            integrate: load(integrate)?,
            composite: load(composite)?,
            pages: match pages {
                Some([demand, budget]) => Some([load(demand)?, load(budget)?]),
                None => None,
            },
        })
    }

    pub(crate) fn reserve(
        &self,
        p: &mut Preparation,
        render: [u32; 2],
        display: [u32; 2],
        virtual_sun: bool,
    ) -> Result<(), GraphError> {
        let grid = Grid::new(self.settings.quality, display)?;
        p.reserve_sampler(LINEAR);
        p.reserve_sampler(SamplerDescriptor::NearestClamp);
        reserve_upload(p, PARAMETERS, PARAM_BYTES)?;
        reserve_upload(p, VOLUMES, VOLUME_BYTES)?;
        p.reserve_transient_image(DEPTH, ImageDesc::rgba16_float(grid.size[0], grid.size[1]))?;
        for (name, desc) in FIELDS.into_iter().zip(grid.fields()) {
            if self.settings.history {
                p.add_working_set(WorkingSet {
                    resources: &[ResourceClass::Image { desc, count: 2 }],
                    ..Default::default()
                })?;
                p.add_graph_requirements(GraphRequirements::imports(name, 2, 1)?)?;
            } else {
                p.reserve_transient_image(name, desc)?;
            }
        }
        p.reserve_transient_image(INTEGRATE, grid.fields()[0])?;
        p.reserve_transient_image(COMPOSITE, ImageDesc::rgba16_float(render[0], render[1]))?;
        p.reserve_dispatch(DEPTH, &self.depth)?;
        p.reserve_dispatch(INJECT, &self.inject)?;
        p.reserve_dispatch(INTEGRATE, &self.integrate)?;
        p.reserve_dispatch(COMPOSITE, &self.composite)?;
        if virtual_sun && let Some([demand, budget]) = &self.pages {
            reserve_upload(p, REQUEST, DEMAND_BYTES)?;
            p.reserve_dispatch(REQUEST, demand)?;
            p.reserve_dispatch(MERGE, budget)?;
        }
        Ok(())
    }
}

fn reserve_upload(p: &mut Preparation, name: &'static str, size: u64) -> Result<(), GraphError> {
    p.reserve_buffer(BufferDesc { size }, 1)?;
    p.add_graph_requirements(GraphRequirements {
        resources: 1,
        passes: 1,
        accesses: 1,
        upload_bytes: size as usize,
        name_bytes: 2 * name.len(),
        ..Default::default()
    })
}

#[derive(Clone, Copy)]
enum Kernel {
    Depth,
    Inject,
    Integrate(FroxelQuality),
    Composite,
    Demand,
    Budget,
}

impl Kernel {
    fn module(self) -> &'static str {
        match self {
            Self::Depth => "froxel_depth.comp",
            Self::Inject => "froxel_inject.comp",
            Self::Integrate(_) => "froxel_integrate.comp",
            Self::Composite => "froxel_composite.comp",
            Self::Demand => "froxel_demand.comp",
            Self::Budget => "froxel_budget.comp",
        }
    }

    fn import(
        self,
        format: ShaderFormat,
        bytes: &[u8],
    ) -> Result<ManagedProgram, ShaderImportError> {
        use BindingType::*;
        let shaders = crate::shader_assets::module(format, self.module(), bytes, &[])?;
        let image = (SampledImage, 0);
        let depth = (SampledDepth, 0);
        let sampler = (Sampler, 0);
        let params = (Uniform, PARAM_BYTES);
        let hdr = ImageFormat::Rgba16Float;
        let candidates = DEMAND_BYTES;
        let mask = virtual_shadow::REQUEST_BYTES as u64;
        let mut workgroups = DispatchWorkgroups::Image2d {
            group: 1,
            binding: 0,
        };
        let mut group_size = [8, 8, 1];
        let (inputs, outputs): (&[_], &[_]) = match self {
            Self::Depth => (&[params, depth, sampler], &[hdr]),
            Self::Inject => (
                &[
                    params,
                    (Uniform, VOLUME_BYTES),
                    image,
                    image,
                    (Uniform, crate::pbr::VIEW_BYTES as u64),
                    image,
                    depth,
                    image,
                    depth,
                    depth,
                    image,
                    image,
                    image,
                    image,
                    sampler,
                ],
                &[hdr, hdr, ImageFormat::Rgba8Unorm],
            ),
            Self::Integrate(quality) => {
                workgroups = DispatchWorkgroups::ImageGrid2d {
                    group: 0,
                    binding: 4,
                    storage_scale: quality.atlas_scale(),
                };
                (&[params, image, image, image, image], &[hdr])
            }
            Self::Composite => (&[params, depth, image, image, sampler, image], &[hdr]),
            Self::Demand => {
                workgroups = DispatchWorkgroups::Fixed([8, 5, 1]);
                (
                    &[
                        (Uniform, virtual_shadow::CAMERA_BYTES as u64),
                        params,
                        depth,
                        (StorageReadWrite, candidates),
                    ],
                    &[],
                )
            }
            Self::Budget => {
                group_size = [128, 1, 1];
                workgroups = DispatchWorkgroups::Fixed([1, 1, 1]);
                (
                    &[params, (StorageRead, candidates), (StorageReadWrite, mask)],
                    &[],
                )
            }
        };
        let bindings: Vec<_> = inputs
            .iter()
            .enumerate()
            .map(|(i, &(kind, min_size))| BindingLayout {
                group: 0,
                binding: i as u32,
                kind,
                min_size,
                stages: ShaderStages::COMPUTE,
            })
            .chain(outputs.iter().enumerate().map(|(i, &fmt)| BindingLayout {
                group: 1,
                binding: i as u32,
                kind: StorageImageWrite(fmt),
                min_size: 0,
                stages: ShaderStages::COMPUTE,
            }))
            .collect();
        let sizes: Vec<_> = bindings.iter().map(|b| b.min_size).collect();
        // SAFETY: import selects the reviewed binary by digest. Image reads are
        // clamped to each view and writes cover the complete output extent.
        // Integration uses the sampled depth View's dimensions and the checked
        // atlas scale. Each active invocation writes one disjoint column across
        // all layers, regardless of uniform contents. The page
        // kernels use bounded 512-word masks, atomic OR for competing marks
        // and one writer per word in the final workgroup.
        unsafe {
            ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                entry: "main",
                workgroup_size: group_size,
                bindings: &bindings,
                dispatch: DispatchContract {
                    workgroups,
                    bytes: &sizes,
                },
                shaders,
            })
        }
    }
}
