//! PBR program descriptors and Graph passes shared by the standard techniques.

use crate::shader_binaries::raster_assets;

// Only the reviewed immutable asset declarations may use renderer's trusted
// shader import. All bindings and graph construction use safe APIs.
#[allow(unsafe_code)]
mod programs;

#[allow(unsafe_code)]
mod assets;
pub(crate) use assets::{occlusion, visibility};
pub mod deferred;
mod shadow;
pub use assets::PbrShaderAssets;
pub use assets::compiled::ReviewedMaterials;
pub(crate) use assets::coverage::CoveragePrograms;
pub use shadow::add_shadow_pass;
pub(crate) use shadow::{SHADOW_PASSES, add_depth_pass};

#[allow(unsafe_code)]
mod transforms;

pub(crate) use programs::SHADOW;
pub use programs::{
    ForwardPass, INSTANCE_INLINE_BYTES, blend_program, forward_plus, opaque_program,
    shadow_program, supports_compact_surface_pages,
};
pub(crate) use programs::{
    after_depth, lightmapped_program, world_depth_program, world_id_program,
};
pub(crate) use transforms::{
    TransformTechnique, character_program, model_depth_program, model_id_program,
    transformed_programs,
};
pub use transforms::{transformed_opaque_program, transformed_shadow_program};

use sashiko_renderer_core::program::ManagedRasterProgram;

/// Immutable Programs already accepted through the Renderer's trust boundary.
/// Custom Forward Programs must match the ABI of their respective roles.
pub struct ForwardPrograms {
    pub opaque: ManagedRasterProgram,
    pub blend: ManagedRasterProgram,
    pub shadow: ManagedRasterProgram,
}

impl Default for ForwardPrograms {
    fn default() -> Self {
        Self {
            opaque: opaque_program(),
            blend: blend_program(),
            shadow: shadow_program(),
        }
    }
}
