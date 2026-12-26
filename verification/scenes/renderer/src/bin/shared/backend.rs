//! Backend policy shared by the package viewer and texture inspector.
use sashiko_renderer_pbr::{PipelineResult, core::runtime::RuntimeConfig};
use std::ffi::OsStr;

pub(super) const DEFAULT: &str = if cfg!(all(windows, feature = "d3d12", not(feature = "vulkan"))) {
    "d3d12"
} else {
    "vulkan"
};

pub(super) fn select(name: &OsStr) -> PipelineResult<RuntimeConfig> {
    #[cfg(feature = "vulkan")]
    if name == "vulkan" {
        return Ok(RuntimeConfig::Vulkan(Default::default()));
    }
    #[cfg(all(windows, feature = "d3d12"))]
    if name == "d3d12" {
        return Ok(RuntimeConfig::D3D12(Default::default()));
    }
    Err(format!("unknown or unavailable backend: {name:?}").into())
}

// With no native backend, select() always fails and the monitor has no arms.
#[cfg_attr(
    not(any(feature = "vulkan", all(windows, feature = "d3d12"))),
    allow(unused_variables)
)]
pub(super) mod validation {
    use sashiko_renderer_pbr::core as sashiko_renderer_core;
    include!("../../../../../../crates/sashiko-renderer/examples/support/validation.rs");
}
