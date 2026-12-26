//! Synchronous scene producer for replay and measurement on the renderer's queue.
use super::{Acceleration, Buffer, Commands, Device, Memory, Result, Usage, barrier, geometry};
use ash::vk;
use sashiko_renderer_pbr::core::{program::StaticRayQueryScene, vulkan::VulkanRuntime};
use std::{num::NonZeroU32, sync::Arc, time::Duration};

/// A translated copy of an opaque mesh. Instances share its world-normal and material records.
#[derive(Clone, Copy)]
pub struct OpaqueInstance {
    pub mesh: usize,
    pub translation: [f32; 3],
}

struct Mesh {
    _blas: Acceleration,
    address: u64,
    first_triangle: u32,
}

struct Slot {
    tlas: Acceleration,
    meshes: Arc<[Mesh]>,
}
// SAFETY: Only immutable, device-local AS storage escapes the builder. Its
// command and mapped input buffers remain private. Rebuilding requires unique
// ownership of the slot after any captured graphs and GPU leases have retired.
unsafe impl Send for Slot {}
// SAFETY: Sharing pins both AS levels for read-only traversal.
unsafe impl Sync for Slot {}

pub struct OpaqueInstanceScenes {
    slots: Vec<Arc<Slot>>,
    dev: Arc<Device>,
    commands: Commands,
    input: Buffer,
    _scratch: Buffer,
    scratch_address: u64,
    records: Vec<u8>,
    triangle_count: NonZeroU32,
}

fn geometry_at(address: u64) -> vk::AccelerationStructureGeometryKHR<'static> {
    vk::AccelerationStructureGeometryKHR::default()
        .geometry_type(vk::GeometryTypeKHR::INSTANCES)
        .geometry(vk::AccelerationStructureGeometryDataKHR {
            instances: vk::AccelerationStructureGeometryInstancesDataKHR::default().data(
                vk::DeviceOrHostAddressConstKHR {
                    device_address: address,
                },
            ),
        })
}

fn build_info() -> vk::AccelerationStructureBuildGeometryInfoKHR<'static> {
    vk::AccelerationStructureBuildGeometryInfoKHR::default()
        .ty(vk::AccelerationStructureTypeKHR::TOP_LEVEL)
        .flags(vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_BUILD)
        .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
}

impl OpaqueInstanceScenes {
    /// Prepare shared BLASes, independent TLAS slots, instance upload and scratch capacity.
    /// DDGI world records for the meshes must be concatenated in this order.
    pub fn new(
        runtime: &VulkanRuntime,
        meshes: &[&[[[f32; 3]; 3]]],
        capacity: u32,
        slots: usize,
    ) -> Result<Self> {
        if !runtime.ray_query_enabled() || meshes.is_empty() || capacity == 0 || slots == 0 {
            return Err("instance scenes require ray query, meshes and nonzero capacity".into());
        }
        let dev = Device::new(runtime.external_device())?;
        let mut commands = Commands::new(&dev)?;
        let mut compiled = Vec::with_capacity(meshes.len());
        let mut total = 0u32;
        let alignment = geometry::scratch_alignment(
            &dev,
            meshes.iter().map(|m| m.len()).max().unwrap(),
            2,
            capacity.into(),
        )
        .ok_or("opaque instances exceed device AS limits")?;
        for &mesh in meshes {
            let first_triangle = total;
            total = total
                .checked_add(u32::try_from(mesh.len())?)
                .ok_or("triangle count overflow")?;
            if mesh.is_empty()
                || first_triangle > 0x00ff_ffff
                || total > i32::MAX as u32
                || mesh.len() > u32::MAX as usize / 3
                || mesh.iter().flatten().flatten().any(|x| !x.is_finite())
            {
                return Err("invalid instanced mesh or triangle offset".into());
            }
            let blas = geometry::triangle_blas(
                &dev,
                &mut commands,
                mesh.iter().copied(),
                mesh.len(),
                alignment,
            )?;
            // SAFETY: The completed BLAS is retained for every TLAS referencing its address.
            let address = unsafe {
                dev.acceleration.get_acceleration_structure_device_address(
                    &vk::AccelerationStructureDeviceAddressInfoKHR::default()
                        .acceleration_structure(blas.handle),
                )
            };
            compiled.push(Mesh {
                _blas: blas,
                address,
                first_triangle,
            });
        }
        let meshes: Arc<[Mesh]> = compiled.into();
        let bytes = u64::from(capacity) * 64;
        let input = Buffer::new(
            &dev,
            bytes,
            Usage::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR | Usage::SHADER_DEVICE_ADDRESS,
            Memory::HOST_ACCESS_SEQUENTIAL_WRITE,
        )?;
        if !input.address().is_multiple_of(16) {
            return Err("unaligned instance records".into());
        }
        let geometries = [geometry_at(input.address())];
        let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
        // SAFETY: Exactly one instance geometry, with the maximum count and flags used for every build.
        unsafe {
            dev.acceleration.get_acceleration_structure_build_sizes(
                vk::AccelerationStructureBuildTypeKHR::DEVICE,
                &build_info().geometries(&geometries),
                &[capacity],
                &mut sizes,
            );
        }
        let scratch = Buffer::new(
            &dev,
            sizes
                .build_scratch_size
                .checked_add(alignment)
                .ok_or("scratch size overflow")?,
            Usage::STORAGE_BUFFER | Usage::SHADER_DEVICE_ADDRESS,
            Memory::empty(),
        )?;
        let mut allocated = Vec::with_capacity(slots);
        for _ in 0..slots {
            let tlas = geometry::allocate(
                &dev,
                vk::AccelerationStructureTypeKHR::TOP_LEVEL,
                sizes.acceleration_structure_size,
            )?;
            allocated.push(Arc::new(Slot {
                tlas,
                meshes: meshes.clone(),
            }));
        }
        Ok(Self {
            slots: allocated,
            dev,
            commands,
            input,
            scratch_address: scratch.address().next_multiple_of(alignment),
            _scratch: scratch,
            records: Vec::with_capacity(usize::try_from(bytes)?),
            triangle_count: total.try_into()?,
        })
    }

    pub fn enable_timing(&mut self) -> Result<()> {
        if self.commands.timing.is_none() {
            self.commands.enable_timing()?;
        }
        Ok(())
    }

    /// Wall-clock callers explicitly opt into waiting for this build's fence.
    /// A busy destination is rejected immediately. The optional duration is GPU build time.
    pub fn build_and_wait(
        &mut self,
        index: usize,
        instances: &[OpaqueInstance],
    ) -> Result<(StaticRayQueryScene, Option<Duration>)> {
        let slot = self.slots.get_mut(index).ok_or("invalid TLAS slot")?;
        let unique = Arc::get_mut(slot).ok_or("TLAS slot is still referenced")?;
        if instances.len() as u64 > self.input.size / 64 {
            return Err("instance capacity exceeded".into());
        }
        self.records.clear();
        for instance in instances {
            let mesh = unique
                .meshes
                .get(instance.mesh)
                .ok_or("unknown instance mesh")?;
            let [x, y, z] = instance.translation;
            if !instance.translation.iter().all(|v| v.is_finite()) {
                return Err("nonfinite instance translation".into());
            }
            for word in [1., 0., 0., x, 0., 1., 0., y, 0., 0., 1., z] {
                self.records.extend(word.to_le_bytes());
            }
            self.records
                .extend((mesh.first_triangle | 0xff00_0000).to_le_bytes());
            self.records.extend(0u32.to_le_bytes());
            self.records.extend(mesh.address.to_le_bytes());
        }
        if !instances.is_empty() {
            self.input.write(&self.records)?;
        }
        let geometries = [geometry_at(self.input.address())];
        let info = build_info()
            .geometries(&geometries)
            .dst_acceleration_structure(unique.tlas.handle)
            .scratch_data(vk::DeviceOrHostAddressKHR {
                device_address: self.scratch_address,
            });
        let ranges = [vk::AccelerationStructureBuildRangeInfoKHR::default()
            .primitive_count(instances.len() as u32)];
        let before = self.commands.timing.as_ref().map(|t| t.gpu);
        self.commands.run(|cmd| {
            // SAFETY: Exclusive destination and scratch sized for the prepared maximum.
            // The submitted instance upload and all referenced BLASes live until the fence.
            unsafe {
                self.dev
                    .acceleration
                    .cmd_build_acceleration_structures(cmd, &[info], &[&ranges]);
            }
            barrier(
                &self.dev,
                cmd,
                vk::PipelineStageFlags::ACCELERATION_STRUCTURE_BUILD_KHR,
                vk::AccessFlags::ACCELERATION_STRUCTURE_WRITE_KHR,
                vk::PipelineStageFlags::COMPUTE_SHADER
                    | vk::PipelineStageFlags::ACCELERATION_STRUCTURE_BUILD_KHR,
                vk::AccessFlags::ACCELERATION_STRUCTURE_READ_KHR
                    | vk::AccessFlags::ACCELERATION_STRUCTURE_WRITE_KHR,
            );
        })?;
        let elapsed = before.and_then(|v| {
            self.commands
                .timing
                .as_ref()
                .filter(|t| !t.missing_gpu)
                .map(|t| t.gpu - v)
        });
        // SAFETY: The build barrier and fence have completed. Custom indices and BLAS triangle
        // counts bound every world record. Reusing this slot requires all clones to retire.
        let scene = unsafe {
            StaticRayQueryScene::new(
                self.dev.host.clone(),
                slot.tlas.handle,
                self.triangle_count,
                slot.clone(),
            )
        };
        Ok((scene, elapsed))
    }
}
