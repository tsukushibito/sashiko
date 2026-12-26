//! Standalone setup shared by the DDGI test and benchmark hosts.
use super::Result;
use sashiko_renderer_pbr::core::{
    program::StaticRayQueryScene,
    vulkan::{RuntimeConfig, ValidationMode, VulkanRuntime},
};

/// Prepared device, immutable scene and retained AS allocator bytes after scratch retirement.
pub struct PreparedOpaqueScene {
    pub runtime: VulkanRuntime,
    pub scene: StaticRayQueryScene,
    pub acceleration_allocation_bytes: u64,
}
/// Build a TLAS whose committed opaque primitive IDs index the supplied triangle slice.
pub fn prepare_opaque_ray_query_scene(
    triangles: &[[[f32; 3]; 3]],
    config: RuntimeConfig,
    validation: ValidationMode,
) -> Result<PreparedOpaqueScene> {
    let runtime = VulkanRuntime::try_new_ray_query(config, validation)?
        .ok_or("Vulkan hardware ray query unavailable")?;
    let (scene, acceleration_allocation_bytes) = runtime.build_opaque_ray_query_scene(triangles)?;
    Ok(PreparedOpaqueScene {
        runtime,
        scene,
        acceleration_allocation_bytes,
    })
}
