//! PBR program descriptors and Graph passes shared by the standard techniques.

use crate::shader_binaries::raster_assets;

// Only the reviewed immutable asset declarations may use renderer's trusted
// shader import. All bindings and graph construction use safe APIs.
#[allow(unsafe_code)]
mod programs;

#[allow(unsafe_code)]
mod assets;
pub(crate) use assets::{occlusion, visibility};
#[cfg(feature = "shader-inventory")]
mod inventory;
#[cfg(feature = "shader-inventory")]
pub use inventory::RasterInventory;
mod shadow;
pub use assets::PbrShaderAssets;
pub use assets::compiled::ReviewedMaterials;
pub(crate) use assets::coverage::CoveragePrograms;
pub use shadow::add_shadow_pass;
pub(crate) use shadow::{SHADOW_PASSES, add_depth_pass};

#[allow(unsafe_code)]
mod transforms;

#[allow(unsafe_code)]
pub(crate) mod meadow;

pub(crate) use programs::SHADOW;
pub(crate) use programs::{
    after_depth, lightmapped_program, world_depth_program, world_id_program,
};
pub use programs::{
    blend_program, forward_plus, opaque_program, shadow_program, supports_compact_surface_pages,
};
pub(crate) use transforms::{
    TransformTechnique, character_program, model_depth_program, model_id_program,
    transformed_programs,
};
pub use transforms::{transformed_opaque_program, transformed_shadow_program};

use sashiko_renderer_core::program::ManagedRasterProgram;

/// Template programs for the sun-only and tiled Forward+ layouts.
pub(crate) struct RasterTemplates {
    pub opaque: ManagedRasterProgram,
    pub blend: ManagedRasterProgram,
    pub shadow: ManagedRasterProgram,
}

impl Default for RasterTemplates {
    fn default() -> Self {
        Self {
            opaque: opaque_program(),
            blend: blend_program(),
            shadow: shadow_program(),
        }
    }
}
