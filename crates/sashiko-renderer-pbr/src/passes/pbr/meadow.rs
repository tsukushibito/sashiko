//! Native, single-sample grass material and lighting passes.

use super::{
    PbrShaderAssets,
    programs::*,
    transforms::{appended, full},
};
use crate::core::{
    ImageFormat::{Rg32Uint, Rgba16Float},
    graph::GraphError,
    program::*,
};
use crate::shader_assets;

// Standard PBR binds the camera, material and four texture/sampler pairs
// before lighting. The transformed variant ends with the instance page.
const SURFACE_END: usize = 10;
const MATERIAL_PAIRS: usize = 4;
pub(crate) const LIGHT_BINDINGS: usize = 17;

static SURFACE: RasterProgramDescriptor = RasterProgramDescriptor {
    parameters: NO_PARAMETERS,
    vertex_attributes: &[OPAQUE.vertex_attributes[0]],
    color_outputs: &[Rg32Uint, Rg32Uint, Rgba16Float, Rg32Uint],
    bindings: &appended::<_, 11>(
        OPAQUE.bindings.split_at(SURFACE_END).0,
        full::FORWARD.bindings[OPAQUE.bindings.len()],
    ),
    binding_bytes: &appended::<_, 11>(
        OPAQUE.binding_bytes.split_at(SURFACE_END).0,
        full::FORWARD.binding_bytes[OPAQUE.binding_bytes.len()],
    ),
    sampling_pairs: OPAQUE.sampling_pairs.split_at(MATERIAL_PAIRS).0,
    shaders: super::raster_assets!(
        raster: ("meadow_surface.vert", "meadow_surface.frag"),
        inline_constants: None,
        nonfiltering: &[],
    ),
    depth: DepthState::Required {
        compare: CompareOp::LessEqual,
        write: true,
        require_load: true,
    },
    ..full::FORWARD
};
pub(crate) fn crowns(assets: &PbrShaderAssets) -> Result<ManagedRasterProgram, GraphError> {
    static CROWNS: RasterProgramDescriptor = RasterProgramDescriptor {
        parameters: full::FORWARD.parameters,
        vertex_attributes: full::FORWARD.vertex_attributes,
        shaders: super::raster_assets!(
            raster: ("crown_surface.vert", "crown_surface.frag"),
            inline_constants: Some(D3D12InlineConstantBinding { register: 7, space: 0 }),
            nonfiltering: &[],
        ),
        ..SURFACE
    };
    // SAFETY: Full-tier instances use the same vertex layout, first
    // transform and bounded page as forward PBR. The camera, typed
    // material and output attachments are identical to SURFACE.
    assets.resolve(unsafe { ManagedRasterProgram::from_trusted_descriptor(&CROWNS) })
}

pub(crate) fn surface(assets: &PbrShaderAssets) -> Result<ManagedRasterProgram, GraphError> {
    // SAFETY: Only position is fetched, at the usual stride. The pinned
    // vertex module clamps instance IDs to a full transform page. The
    // fragment uses the camera and typed material prefix and emits
    // three unsigned pairs and one floating-point target. Surviving
    // fragments write depth after both material and LOD coverage.
    assets.resolve(unsafe { ManagedRasterProgram::from_trusted_descriptor(&SURFACE) })
}

const fn loaded(compare: CompareOp) -> DepthState {
    DepthState::Required {
        compare,
        write: false,
        require_load: true,
    }
}

/// Forward-only motion uses the same camera, alpha coverage and full
/// transform page as the masked depth pass. The vertex grid needs no
/// per-draw transform offset or other inline constants.
pub(crate) fn motion(assets: &PbrShaderAssets) -> Result<ManagedRasterProgram, GraphError> {
    static MOTION: RasterProgramDescriptor = RasterProgramDescriptor {
        vertex_attributes: SURFACE.vertex_attributes,
        parameters: NO_PARAMETERS,
        color_outputs: &[Rgba16Float],
        depth: loaded(CompareOp::Equal),
        shaders: super::raster_assets!(
            raster: ("meadow_surface.vert", "meadow_motion.frag"),
            inline_constants: None,
            nonfiltering: &[],
        ),
        ..full::CAMERA_DEPTH
    };
    // SAFETY: Same bounded grid fetch as SURFACE. The pinned fragment has
    // only the material and alpha/sampler bindings of CAMERA_DEPTH. It can
    // discard or write one finite colour, never depth or a storage resource.
    assets.resolve(unsafe { ManagedRasterProgram::from_trusted_descriptor(&MOTION) })
}

pub(crate) fn lighting(assets: &PbrShaderAssets) -> Result<ManagedRasterProgram, GraphError> {
    const NAME: &str = "meadow_light.frag";
    let (format, code) = assets.lighting_stage(NAME)?;
    let shader = shader_assets::module(format, NAME, &code, &[])
        .map_err(|e| GraphError::invalid_input(e.to_string()))?;

    // Four point loads replace the material textures and samplers. Reuse
    // the complete lighting suffix with its original ranges and samplers.
    let mut bindings = [CAMERA; LIGHT_BINDINGS];
    bindings[0].stages = ShaderStages::FRAGMENT;
    bindings[1] = MATERIAL;
    for (index, binding) in bindings[2..6].iter_mut().enumerate() {
        *binding = image(1, index as u32);
        if index != 2 {
            binding.kind = BindingType::SampledUint;
        }
    }
    bindings[6..].copy_from_slice(&OPAQUE.bindings[SURFACE_END..]);
    let bytes = bindings.map(|b| b.min_size);
    let layout = RasterProgramDescriptor {
        entry: "main",
        vertex_stride: 0,
        secondary_vertex_stride: 0,
        vertex_attributes: &[],
        parameters: NO_PARAMETERS,
        color_outputs: &[Rgba16Float; 4],
        bindings: &bindings,
        binding_bytes: &bytes,
        sampling_pairs: &OPAQUE.sampling_pairs[MATERIAL_PAIRS..],
        depth: loaded(CompareOp::Always),
        blend: BlendState::Replace,
        shaders: fullscreen_triangle_shaders(shader, None),
    };
    // SAFETY: Core supplies the fullscreen triangle. The pinned fragment
    // reads the four same-extent attachments at pixel coordinates and uses
    // the same bounded environment, probe and shadow accesses as standard PBR.
    unsafe { ManagedRasterProgram::from_trusted_owned_descriptor(layout) }
        .map_err(|e| GraphError::invalid_input(e.to_string()))
}
