//! Concrete offline execution selected before any receivers are integrated.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BakeMethod {
    Cpu,
    VulkanRayQuery,
    VulkanCompute,
    D3D12Compute,
}

/// Facts from the device and shader that will run this stage. A subsequent
/// execution error fails the stage; the selected implementation stays fixed.
#[derive(Clone)]
pub struct BakeExecution {
    pub method: BakeMethod,
    pub device: String,
    pub driver: String,
    pub shader: Option<&'static [u8]>,
}

impl BakeExecution {
    pub(crate) fn cpu() -> Self {
        Self {
            method: BakeMethod::Cpu,
            device: std::env::consts::ARCH.into(),
            driver: String::new(),
            shader: None,
        }
    }

    #[cfg(feature = "vulkan")]
    pub(crate) fn vulkan(
        runtime: &sashiko_renderer_pbr::core::vulkan::VulkanRuntime,
        method: BakeMethod,
        shader: &'static [u8],
    ) -> Self {
        let info = runtime.device_info();
        Self {
            method,
            device: format!(
                "{:04x}:{:04x} {}",
                info.vendor_id, info.device_id, info.name
            ),
            driver: format!(
                "{}:{}:{}:{}",
                info.driver_id_raw,
                info.driver_version_raw,
                info.api_version_raw,
                info.driver_info.as_deref().unwrap_or("")
            ),
            shader: Some(shader),
        }
    }
}

#[cfg(feature = "vulkan")]
#[derive(Default, Clone, Copy)]
pub struct DispatchTiming {
    pub gpu: std::time::Duration,
    pub wait: std::time::Duration,
    pub transfer: std::time::Duration,
    pub missing_gpu: bool,
    /// Extra counters for the synchronous Vulkan ray-query executor.
    #[cfg(feature = "vulkan")]
    pub ray_query: RayQueryTiming,
}
#[cfg(feature = "vulkan")]
#[derive(Default, Clone, Copy)]
pub struct RayQueryTiming {
    pub dispatches: u64,
    pub receivers: u64,
    pub upload: std::time::Duration,
    pub readback: std::time::Duration,
    pub record_submit: std::time::Duration,
    /// Host-observed time from fence return to the next queue submission in this period.
    pub between_submits: std::time::Duration,
}
