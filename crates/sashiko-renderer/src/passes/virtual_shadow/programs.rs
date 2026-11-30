//! Imported programs for paged directional shadows.
use super::*;
use crate::shader_assets::{ShaderFormat, module, raster, verify};
use sashiko_renderer_core::program::{
    D3D12InlineConstantBinding, D3D12RasterShaders, ManagedProgram, ManagedRasterProgram,
    RasterShaderStages, ShaderBinaries, ShaderImportError,
};

#[derive(Clone, Debug)]
pub struct VirtualShadowPrograms {
    pub(super) requests: ManagedProgram,
    pub(super) retain: ManagedProgram,
    pub(super) page_state: ManagedProgram,
    pub(super) count: ManagedProgram,
    pub(super) assign: ManagedProgram,
    pub(super) cull_casters: ManagedProgram,
    pub(super) caster_counts: ManagedProgram,
    pub(super) invalidate: ManagedProgram,
    pub(super) pack_table: ManagedProgram,
    pub(super) resolve: Option<ManagedProgram>,
    pub(super) camera_depth: ManagedRasterProgram,
    pub(super) caster: ManagedRasterProgram,
    pub(super) clear_tile: ManagedRasterProgram,
}

impl VirtualShadowPrograms {
    const REQUESTS: &'static str = "virtual_shadow/requests.comp";
    const RETAIN: &'static str = "virtual_shadow/retain.comp";
    const PAGE_STATE: &'static str = "virtual_shadow/page_state.comp";
    const COUNT: &'static str = "virtual_shadow/count.comp";
    const ASSIGN: &'static str = "virtual_shadow/assign.comp";
    const CULL_CASTERS: &'static str = "virtual_shadow/cull_casters.comp";
    const CASTER_COUNTS: &'static str = "virtual_shadow/caster_counts.comp";
    const INVALIDATE: &'static str = "virtual_shadow/invalidate.comp";
    const PACK_TABLE: &'static str = "virtual_shadow/pack_table.comp";
    const RESOLVE: &'static str = "virtual_shadow/resolve.comp";
    const CAMERA: &'static str = "virtual_shadow/camera_depth.vert";
    const MASK: &'static str = "shadow_transformed.frag";
    const CASTER: &'static str = "virtual_shadow/caster.vert";
    const CLIPPED: &'static str = "virtual_shadow/caster_clipped.vert";
    const FRAGMENT: &'static str = "virtual_shadow/caster.frag";
    const CLEAR: &'static str = "virtual_shadow/clear_tile.vert";

    pub fn modules(
        format: ShaderFormat,
        inspect_visibility: bool,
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
            Self::MASK,
            Self::CASTER,
            Self::FRAGMENT,
            Self::CLEAR,
        ]
        .into_iter()
        .chain((format == ShaderFormat::SpirV).then_some(Self::CLIPPED))
        .chain(inspect_visibility.then_some(Self::RESOLVE))
    }

    pub fn import<E: From<ShaderImportError>>(
        format: ShaderFormat,
        inspect_visibility: bool,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Self, E> {
        if format == ShaderFormat::Wgsl {
            return Err(ShaderImportError::MissingBinaries.into());
        }
        let mut kernel = |name, layout: &ComputeProgramDescriptor| -> Result<ManagedProgram, E> {
            let bytes = read(name)?;
            let shaders = module(format, name, &bytes, &[])?;
            // SAFETY: each name pins the audited kernel to its dispatch and buffer layout.
            Ok(unsafe {
                ManagedProgram::from_trusted_owned_descriptor(ComputeProgramDescriptor {
                    shaders,
                    ..*layout
                })?
            })
        };
        let requests = kernel(Self::REQUESTS, requests_layout())?;
        let retain = kernel(Self::RETAIN, retain_layout())?;
        let page_state = kernel(Self::PAGE_STATE, page_state_layout())?;
        let count = kernel(Self::COUNT, count_layout())?;
        let assign = kernel(Self::ASSIGN, assign_layout())?;
        let cull_casters = kernel(Self::CULL_CASTERS, cull::cull_casters_layout())?;
        let caster_counts = kernel(Self::CASTER_COUNTS, cull::caster_counts_layout())?;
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
        let vertex = read(Self::CASTER)?;
        let frag = read(Self::FRAGMENT)?;
        let shaders = raster(
            format,
            (Self::CASTER, Self::FRAGMENT),
            &vertex,
            &frag,
            inline,
            &[],
        )?;
        let caster = if format == ShaderFormat::SpirV {
            #[cfg(feature = "vulkan")]
            {
                let clipped = read(Self::CLIPPED)?;
                verify(format, Self::CLIPPED, &clipped)?;
                // SAFETY: the pinned clip-distance variant retains the caster ABI and page bounds.
                unsafe {
                    ManagedRasterProgram::from_trusted_clip_distance_template(
                        caster::caster_layout(),
                        shaders,
                        &clipped,
                    )?
                }
            }
            #[cfg(not(feature = "vulkan"))]
            return Err(ShaderImportError::MissingBinaries.into());
        } else {
            // SAFETY: the pinned stages guard table indices before all indirect reads.
            unsafe {
                ManagedRasterProgram::from_trusted_template(caster::caster_layout(), shaders)?
            }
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
            requests,
            retain,
            page_state,
            count,
            assign,
            cull_casters,
            caster_counts,
            invalidate,
            pack_table,
            resolve,
            camera_depth,
            caster,
            clear_tile,
        })
    }

    /// Prepare a CPU graph without executable GPU stages.
    pub fn metadata() -> Self {
        // SAFETY: these static templates contain no executable shader code.
        unsafe {
            Self {
                requests: ManagedProgram::from_trusted_descriptor(requests_layout()),
                retain: ManagedProgram::from_trusted_descriptor(retain_layout()),
                page_state: ManagedProgram::from_trusted_descriptor(page_state_layout()),
                count: ManagedProgram::from_trusted_descriptor(count_layout()),
                assign: ManagedProgram::from_trusted_descriptor(assign_layout()),
                cull_casters: ManagedProgram::from_trusted_descriptor(cull::cull_casters_layout()),
                caster_counts: ManagedProgram::from_trusted_descriptor(cull::caster_counts_layout()),
                invalidate: ManagedProgram::from_trusted_descriptor(invalidate::invalidate_layout()),
                pack_table: ManagedProgram::from_trusted_descriptor(lighting::pack_table_layout()),
                resolve: Some(ManagedProgram::from_trusted_descriptor(
                    receiver::resolve_layout(),
                )),
                camera_depth: ManagedRasterProgram::from_trusted_descriptor(
                    camera_depth::camera_depth_layout(),
                ),
                caster: ManagedRasterProgram::from_trusted_descriptor(caster::caster_layout()),
                clear_tile: ManagedRasterProgram::from_trusted_descriptor(
                    atlas::clear_tile_layout(),
                ),
            }
        }
    }
}
