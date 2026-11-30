//! Audited Programs used by the explicitly composed Graphs.

pub use sashiko_renderer::passes::pbr::{
    CAMERA_BYTES, INSTANCE_INLINE_BYTES, MATERIAL_BYTES, VERTEX_BYTES, deferred,
};
pub use sashiko_renderer::pbr_forward_plus as forward_plus;

pub mod visibility;
