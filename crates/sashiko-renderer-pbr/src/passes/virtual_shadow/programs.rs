//! Imported programs for paged directional shadows.
use super::*;
use crate::core::program::{
    D3D12InlineConstantBinding, D3D12RasterShaders, ManagedProgram, ManagedRasterProgram,
    RasterShaderStages, ShaderBinaries, ShaderImportError,
};
use crate::passes::pbr::{CoveragePrograms, PbrShaderAssets};
use crate::shader_assets::{ShaderFormat, module, raster, verify};

/// Optional grouped indexed drawing of rigid meshes with prepared shadow ranges.
#[derive(Clone, Copy, Debug)]
pub struct MeshletOptions {
    /// Number of 32-range groups. Larger caster sets fall back to whole meshes.
    pub max_groups: usize,
    pub cull: bool,
    pub sort: bool,
}

#[derive(Clone, Debug)]
pub(super) struct CasterPrograms {
    pub layout: cull::Layout,
    pub cull_casters: ManagedProgram,
    pub caster_counts: ManagedProgram,
    pub caster: ManagedRasterProgram,
    pub coverage: CoveragePrograms,
}

#[derive(Clone, Debug)]
pub struct VirtualShadowPrograms {
    pub(super) compact_fallback: bool,
    pub(super) requests: ManagedProgram,
    pub(super) retain: ManagedProgram,
    pub(super) page_state: ManagedProgram,
    pub(super) count: ManagedProgram,
    pub(super) assign: ManagedProgram,
    pub(super) casters: CasterPrograms,
    pub(super) meshlets: Option<Box<(MeshletOptions, CasterPrograms)>>,
    pub(super) invalidate: ManagedProgram,
    pub(super) pack_table: ManagedProgram,
    pub(super) resolve: Option<ManagedProgram>,
    pub(super) camera_depth: ManagedRasterProgram,
    pub(super) camera_instances: ManagedRasterProgram,
    pub(super) receivers: CoveragePrograms,
    pub(super) clear_tile: ManagedRasterProgram,
}

fn import_kernel<E: From<ShaderImportError>>(
    format: ShaderFormat,
    name: &'static str,
    layout: &ComputeProgramDescriptor,
    read: &mut impl FnMut(&str) -> Result<Vec<u8>, E>,
) -> Result<ManagedProgram, E> {
    let bytes = read(name)?;
    let shaders = module(format, name, &bytes, &[])?;
    // SAFETY: private callers pair each digest-checked module with its
    // reviewed binding and dispatch contract, including both caster strides.
    Ok(unsafe {
        ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
            shaders,
            ..*layout
        })?
    })
}

impl VirtualShadowPrograms {
    /// Request the receiver's full-resolution page and level seven as a
    /// safety net, skipping redundant intermediate ancestors. Useful when
    /// a moving canopy would invalidate the same region at many scales.
    /// The default requests the complete chain for gradual degradation
    /// when the physical atlas is oversubscribed.
    #[must_use]
    pub fn with_compact_fallback(mut self, compact: bool) -> Self {
        self.compact_fallback = compact;
        self
    }

    /// Select only opacity and sidedness for depth, whole and meshlet draws.
    pub fn with_materials(mut self, assets: &PbrShaderAssets) -> Result<Self, GraphError> {
        self.receivers = CoveragePrograms::prepare(
            assets,
            camera_depth::camera_depth_layout(),
            crate::material::MaterialPass::Caster,
            (Self::CAMERA, Self::MASK),
        )?;
        self.casters.coverage = CoveragePrograms::prepare(
            assets,
            caster::caster_layout::<{ cull::Layout::WHOLE.list }>(),
            crate::material::MaterialPass::Caster,
            (Self::CASTER, Self::FRAGMENT),
        )?;
        if let Some((_, programs)) = self.meshlets.as_deref_mut() {
            programs.coverage = CoveragePrograms::prepare(
                assets,
                caster::caster_layout::<{ cull::Layout::MESHLETS.list }>(),
                crate::material::MaterialPass::Caster,
                (Self::MESHLET, Self::FRAGMENT),
            )?;
        }
        Ok(self)
    }
    pub(crate) fn has_meshlets(&self) -> bool {
        self.meshlets.is_some()
    }

    const REQUESTS: &'static str = "virtual_shadow/requests.comp";
    const RETAIN: &'static str = "virtual_shadow/retain.comp";
    const PAGE_STATE: &'static str = "virtual_shadow/page_state.comp";
    const COUNT: &'static str = "virtual_shadow/count.comp";
    const ASSIGN: &'static str = "virtual_shadow/assign.comp";
    const CULL_CASTERS: &'static str = "virtual_shadow/cull_casters.comp";
    const CASTER_COUNTS: &'static str = "virtual_shadow/caster_counts.comp";
    const MESHLET_CULL: &'static str = "virtual_shadow/cull_meshlets.comp";
    const MESHLET_COUNTS: &'static str = "virtual_shadow/meshlet_counts.comp";
    const MESHLET: &'static str = "virtual_shadow/meshlet.vert";
    const MESHLET_CLIPPED: &'static str = "virtual_shadow/meshlet_clipped.vert";
    const INVALIDATE: &'static str = "virtual_shadow/invalidate.comp";
    const PACK_TABLE: &'static str = "virtual_shadow/pack_table.comp";
    const RESOLVE: &'static str = "virtual_shadow/resolve.comp";
    const CAMERA: &'static str = "virtual_shadow/camera_depth.vert";
    const CAMERA_INSTANCES: &'static str = "virtual_shadow/camera_instances.vert";
    const MASK: &'static str = "shadow_transformed.frag";
    const CASTER: &'static str = "virtual_shadow/caster.vert";
    const CLIPPED: &'static str = "virtual_shadow/caster_clipped.vert";
    const FRAGMENT: &'static str = "virtual_shadow/caster.frag";
    const CLEAR: &'static str = "virtual_shadow/clear_tile.vert";

    #[cfg(feature = "vulkan")]
    pub(crate) fn clipped_vertex(vertex: &str) -> Option<&'static str> {
        match vertex {
            Self::CASTER => Some(Self::CLIPPED),
            Self::MESHLET => Some(Self::MESHLET_CLIPPED),
            _ => None,
        }
    }

    pub fn modules(
        format: ShaderFormat,
        inspect_visibility: bool,
        meshlets: bool,
    ) -> impl Iterator<Item = &'static str> {
        [
            Self::REQUESTS,
            Self::RETAIN,
            Self::PAGE_STATE,
            Self::COUNT,
            Self::ASSIGN,
            Self::CULL_CASTERS,
            Self::CASTER_COUNTS,
            Self::INVALIDATE,
            Self::PACK_TABLE,
            Self::CAMERA,
            Self::CAMERA_INSTANCES,
            Self::MASK,
            Self::CASTER,
            Self::FRAGMENT,
            Self::CLEAR,
        ]
        .into_iter()
        .chain((format == ShaderFormat::SpirV).then_some(Self::CLIPPED))
        .chain(inspect_visibility.then_some(Self::RESOLVE))
        .chain(
            [Self::MESHLET_CULL, Self::MESHLET_COUNTS, Self::MESHLET]
                .into_iter()
                .filter(move |_| meshlets),
        )
        .chain((meshlets && format == ShaderFormat::SpirV).then_some(Self::MESHLET_CLIPPED))
    }

    /// Import only the selected variants. Opt-in meshlet draws require
    /// Vulkan multiDrawIndirect with support for up to 32 commands.
    pub fn import<E: From<ShaderImportError>>(
        format: ShaderFormat,
        inspect_visibility: bool,
        meshlets: Option<MeshletOptions>,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        if format == ShaderFormat::Wgsl {
            return Err(ShaderImportError::MissingBinaries.into());
        }
        let mut kernel = |name, layout| import_kernel(format, name, layout, &mut read);
        let requests = kernel(Self::REQUESTS, requests_layout())?;
        let retain = kernel(Self::RETAIN, retain_layout())?;
        let page_state = kernel(Self::PAGE_STATE, page_state_layout())?;
        let count = kernel(Self::COUNT, count_layout())?;
        let assign = kernel(Self::ASSIGN, assign_layout())?;
        let invalidate = kernel(Self::INVALIDATE, invalidate::invalidate_layout())?;
        let pack_table = kernel(Self::PACK_TABLE, lighting::pack_table_layout())?;
        let resolve = inspect_visibility
            .then(|| kernel(Self::RESOLVE, receiver::resolve_layout()))
            .transpose()?;
        let inline = Some(D3D12InlineConstantBinding {
            register: 7,
            space: 0,
        });
        let camera = read(Self::CAMERA)?;
        let mask = read(Self::MASK)?;
        let shaders = raster(
            format,
            (Self::CAMERA, Self::MASK),
            &camera,
            &mask,
            inline,
            &[],
        )?;
        // SAFETY: the reviewed receiver transforms the shadow stream and alpha-tests its material.
        let camera_depth = unsafe {
            ManagedRasterProgram::from_trusted_template(
                camera_depth::camera_depth_layout(),
                shaders,
            )?
        };
        let transforms = read(Self::CAMERA_INSTANCES)?;
        let shaders = raster(
            format,
            (Self::CAMERA_INSTANCES, Self::MASK),
            &transforms,
            &mask,
            inline,
            &[],
        )?;
        // SAFETY: the reviewed vertex shader saturates both inputs before indexing
        // three rows in a fixed 1024-model page. The coverage fragment is unchanged.
        let camera_instances = unsafe {
            ManagedRasterProgram::from_trusted_template(camera_depth::instances_layout(), shaders)?
        };
        let casters = CasterPrograms::import(format, false, &mut read)?;
        let meshlets = if let Some(options) = meshlets {
            if options.max_groups == 0 {
                return Err(ShaderImportError::InvalidDescriptor(
                    "zero virtual shadow meshlet capacity",
                )
                .into());
            }
            Some(Box::new((
                options,
                CasterPrograms::import(format, true, &mut read)?,
            )))
        } else {
            None
        };
        let clear = read(Self::CLEAR)?;
        verify(format, Self::CLEAR, &clear)?;
        let stages = RasterShaderStages {
            vertex: clear.as_slice(),
            fragment: None,
        };
        let shaders = match format {
            ShaderFormat::SpirV => ShaderBinaries::vulkan(stages),
            ShaderFormat::Dxil => ShaderBinaries::d3d12(D3D12RasterShaders {
                stages,
                inline_constants: None,
            }),
            ShaderFormat::Wgsl => return Err(ShaderImportError::MissingBinaries.into()),
        };
        // SAFETY: the pinned depth-only vertex shader reads bounded page records.
        let clear_tile = unsafe {
            ManagedRasterProgram::from_trusted_template(atlas::clear_tile_layout(), shaders)?
        };
        Ok(Self {
            compact_fallback: false,
            requests,
            retain,
            page_state,
            count,
            assign,
            casters,
            meshlets,
            invalidate,
            pack_table,
            resolve,
            camera_depth,
            camera_instances,
            receivers: Default::default(),
            clear_tile,
        })
    }

    /// Prepare a CPU graph without executable GPU stages.
    pub fn metadata() -> Self {
        // SAFETY: these static templates contain no executable shader code.
        unsafe {
            Self {
                compact_fallback: false,
                requests: ManagedProgram::from_trusted_descriptor(requests_layout()),
                retain: ManagedProgram::from_trusted_descriptor(retain_layout()),
                page_state: ManagedProgram::from_trusted_descriptor(page_state_layout()),
                count: ManagedProgram::from_trusted_descriptor(count_layout()),
                assign: ManagedProgram::from_trusted_descriptor(assign_layout()),
                casters: CasterPrograms {
                    coverage: Default::default(),
                    layout: cull::Layout::WHOLE,
                    cull_casters: ManagedProgram::from_trusted_descriptor(cull::Layout::WHOLE.cull),
                    caster_counts: ManagedProgram::from_trusted_descriptor(
                        cull::Layout::WHOLE.gather,
                    ),
                    caster: ManagedRasterProgram::from_trusted_descriptor(caster::caster_layout::<
                        { cull::Layout::WHOLE.list },
                    >()),
                },
                meshlets: None,
                invalidate: ManagedProgram::from_trusted_descriptor(invalidate::invalidate_layout()),
                pack_table: ManagedProgram::from_trusted_descriptor(lighting::pack_table_layout()),
                resolve: Some(ManagedProgram::from_trusted_descriptor(
                    receiver::resolve_layout(),
                )),
                receivers: Default::default(),
                camera_depth: ManagedRasterProgram::from_trusted_descriptor(
                    camera_depth::camera_depth_layout(),
                ),
                camera_instances: ManagedRasterProgram::from_trusted_descriptor(
                    camera_depth::instances_layout(),
                ),
                clear_tile: ManagedRasterProgram::from_trusted_descriptor(
                    atlas::clear_tile_layout(),
                ),
            }
        }
    }
}

impl CasterPrograms {
    fn import<E: From<ShaderImportError>>(
        format: ShaderFormat,
        grouped: bool,
        mut read: &mut impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        type V = VirtualShadowPrograms;
        let (layout, cull_name, count_name, vertex_name, clipped_name, raster_layout) = if grouped {
            (
                cull::Layout::MESHLETS,
                V::MESHLET_CULL,
                V::MESHLET_COUNTS,
                V::MESHLET,
                V::MESHLET_CLIPPED,
                caster::caster_layout::<{ cull::Layout::MESHLETS.list }>(),
            )
        } else {
            (
                cull::Layout::WHOLE,
                V::CULL_CASTERS,
                V::CASTER_COUNTS,
                V::CASTER,
                V::CLIPPED,
                caster::caster_layout::<{ cull::Layout::WHOLE.list }>(),
            )
        };
        #[cfg(not(feature = "vulkan"))]
        let _ = clipped_name;
        let mut kernel = |name, layout| import_kernel(format, name, layout, &mut read);

        let cull_casters = kernel(cull_name, layout.cull)?;
        let caster_counts = kernel(count_name, layout.gather)?;
        let inline = Some(D3D12InlineConstantBinding {
            register: 7,
            space: 0,
        });
        let vertex = read(vertex_name)?;
        let frag = read(VirtualShadowPrograms::FRAGMENT)?;
        let shaders = raster(
            format,
            (vertex_name, VirtualShadowPrograms::FRAGMENT),
            &vertex,
            &frag,
            inline,
            &[],
        )?;
        let caster = if format == ShaderFormat::SpirV {
            #[cfg(feature = "vulkan")]
            {
                let clipped = read(clipped_name)?;
                verify(format, clipped_name, &clipped)?;
                // SAFETY: the pinned clip-distance variant retains the caster ABI and page bounds.
                unsafe {
                    ManagedRasterProgram::from_trusted_clip_distance_template(
                        raster_layout,
                        shaders,
                        &clipped,
                    )?
                }
            }
            #[cfg(not(feature = "vulkan"))]
            return Err(ShaderImportError::MissingBinaries.into());
        } else {
            // SAFETY: the pinned stages guard table indices before all indirect reads.
            unsafe { ManagedRasterProgram::from_trusted_template(raster_layout, shaders)? }
        };

        Ok(Self {
            layout,
            cull_casters,
            caster_counts,
            caster,
            coverage: Default::default(),
        })
    }
}
