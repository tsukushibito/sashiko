//! Fixed shader programs for Forward PBR and directional shadow maps.

use crate::shader_binaries::raster_assets;

// Only the reviewed immutable asset declarations may use renderer's trusted
// shader import. All bindings and graph construction use safe APIs.
#[allow(unsafe_code)]
mod pbr_programs;

#[allow(unsafe_code)]
mod assets;
pub use assets::{PbrShaderAssets, raster_modules};

#[allow(unsafe_code)]
mod transform_programs;

pub(crate) use pbr_programs::SHADOW;
pub use pbr_programs::{
    CAMERA_BYTES, ForwardPass, INSTANCE_INLINE_BYTES, MATERIAL_BYTES, VERTEX_BYTES, blend_program,
    deferred, opaque_program, shadow_program, supports_compact_surface_pages,
};
pub(crate) use pbr_programs::{
    after_depth, forward_plus, lightmapped_program, world_depth_program,
};
pub(crate) use transform_programs::{
    TransformTechnique, character_program, model_depth_program, transformed_programs,
};
pub use transform_programs::{transformed_opaque_program, transformed_shadow_program};
