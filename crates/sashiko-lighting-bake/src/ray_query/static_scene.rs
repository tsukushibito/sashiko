//! Preparation boundary for sharing immutable opaque bake geometry with a Graph.
use super::{Acceleration, Commands, Device, Result, geometry};
use ash::vk;
use sashiko_renderer::core::{
    program::StaticRayQueryScene,
    vulkan::{RuntimeConfig, ValidationMode, VulkanRuntime},
};
use std::sync::Arc;

struct StaticGeometry {
    tlas: Acceleration,
    _blas: Acceleration,
}
// SAFETY: Both structures and their device-only storage are immutable after the
// build fence. No mapped pointer or mutation API escapes; final drop is exclusive.
unsafe impl Send for StaticGeometry {}
// SAFETY: Shared access only retains the geometry for read-only device traversal.
unsafe impl Sync for StaticGeometry {}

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
    let (scene, acceleration_allocation_bytes) = build_opaque_ray_query_scene(&runtime, triangles)?;
    Ok(PreparedOpaqueScene {
        runtime,
        scene,
        acceleration_allocation_bytes,
    })
}

/// Build static geometry on the device that will draw the camera and update its probes.
pub fn build_opaque_ray_query_scene(
    runtime: &VulkanRuntime,
    triangles: &[[[f32; 3]; 3]],
) -> Result<(StaticRayQueryScene, u64)> {
    if !runtime.ray_query_enabled() {
        return Err("runtime requires enabled Vulkan ray queries".into());
    }
    if triangles.is_empty()
        || triangles.len() > u32::MAX as usize / 3
        || triangles.iter().flatten().flatten().any(|x| !x.is_finite())
    {
        return Err("invalid opaque triangle vertices".into());
    }
    let dev = Device::new(runtime.external_device())?;
    let alignment = geometry::scratch_alignment(&dev, triangles.len(), 2, 1)
        .ok_or("opaque scene exceeds device AS limits")?;
    let mut commands = Commands::new(&dev)?;
    let (tlas, blas) = geometry::scene(
        &dev,
        &mut commands,
        triangles.iter().copied(),
        triangles.len(),
        alignment,
    )?;
    let geometry = Arc::new(StaticGeometry { tlas, _blas: blas });
    // SAFETY: The build submitted on this shared queue publishes AS writes to
    // compute/AS reads and waits for completion. The guard retains both levels.
    let scene = unsafe {
        let address = dev.acceleration.get_acceleration_structure_device_address(
            &vk::AccelerationStructureDeviceAddressInfoKHR::default()
                .acceleration_structure(geometry.tlas.handle),
        );
        StaticRayQueryScene::new(
            runtime.external_device(),
            address.try_into()?,
            (triangles.len() as u32).try_into()?,
            geometry,
        )
    };
    Ok((scene, dev.allocation_bytes()?))
}
