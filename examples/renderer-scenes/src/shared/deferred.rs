//! G-buffer and lighting stages composed by the manual and comparison routes.

pub(crate) use sashiko_renderer::pbr_deferred::passes::{
    DeferredPrograms, Inputs, PLANES, append, plane_descriptors,
};
