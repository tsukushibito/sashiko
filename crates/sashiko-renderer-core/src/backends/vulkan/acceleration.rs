//! Device-local AS storage and single-queue graph recording.
mod opaque;
use super::{
    error::RuntimeError, graph::VulkanRuntime, memory::MemoryOwner, resources::DeviceBuffer,
};
use crate::{
    acceleration::{AccelerationPool, Command, Inputs, Layout, Native, PoolConfig, Sizes},
    program::StaticRayQueryScene,
    runtime::ExecutionError,
    vulkan::VulkanExternalDevice,
};
use ash::{khr::acceleration_structure::Device, vk};
use std::{num::NonZeroU32, sync::Arc};

struct Shared {
    device: VulkanExternalDevice,
    api: Device,
    scratch: DeviceBuffer,
    aligned: u64,
    compact: bool,
}
pub(crate) struct Storage {
    shared: Arc<Shared>,
    resident: Arc<Resident>,
    address: u64,
}
struct Resident {
    handle: vk::AccelerationStructureKHR,
    query: vk::QueryPool,
    api: Device,
    buffer: DeviceBuffer,
}
impl Drop for Resident {
    fn drop(&mut self) {
        // SAFETY: Every command holds the storage until retirement, and the
        // backing buffer and device outlive destruction of the AS and query.
        unsafe {
            if self.query != vk::QueryPool::null() {
                self.buffer
                    .owner
                    .device
                    .raw()
                    .destroy_query_pool(self.query, None);
                native_count(false);
            }
            self.api.destroy_acceleration_structure(self.handle, None);
            native_count(false);
        }
    }
}
fn native_count(_create: bool) {
    #[cfg(feature = "memory-profiling")]
    {
        use crate::measurement::{NativeEvent, record_native};
        record_native(
            if _create {
                NativeEvent::ResourceCreate
            } else {
                NativeEvent::ResourceDestroy
            },
            1,
        );
    }
}
impl Storage {
    pub(crate) fn address(&self) -> u64 {
        self.address
    }
    pub(crate) fn scene(
        &self,
        bound: NonZeroU32,
        guard: Arc<dyn Send + Sync>,
    ) -> StaticRayQueryScene {
        // SAFETY: Only called for a TLAS constructed from checked record
        // ranges. The guard owns every BLAS. Before acceptance, the caller
        // attaches the mandatory producer dependency before exposing it.
        unsafe {
            StaticRayQueryScene::new(
                self.shared.device.clone(),
                self.resident.handle,
                bound,
                guard,
            )
        }
    }
}
fn address(device: &ash::Device, buf: vk::Buffer) -> u64 {
    // SAFETY: Only graph buffers on the enabled device have address usage
    // and VMA device-address memory. They remain pinned by the execution.
    unsafe { device.get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(buf)) }
}
type Geometry = vk::AccelerationStructureGeometryKHR<'static>;
type Build<'a> = vk::AccelerationStructureBuildGeometryInfoKHR<'a>;
fn description(layout: Layout, compact: bool, a: u64, b: u64) -> (Geometry, Build<'static>, u32) {
    use vk::{
        AccelerationStructureTypeKHR as Ty, BuildAccelerationStructureFlagsKHR as Flags,
        DeviceOrHostAddressConstKHR as Addr,
    };
    let geometry = Geometry::default();
    let build = Build::default().mode(vk::BuildAccelerationStructureModeKHR::BUILD);
    match layout {
        Layout::Mesh(m) => {
            let triangles = vk::AccelerationStructureGeometryTrianglesDataKHR::default()
                .vertex_data(Addr { device_address: a })
                .vertex_stride(m.stride.into())
                .vertex_format(vk::Format::R32G32B32_SFLOAT)
                .max_vertex(m.vertices - 1)
                .index_type(vk::IndexType::UINT32)
                .index_data(Addr { device_address: b });
            let flags = if m.deformable {
                Flags::ALLOW_UPDATE | Flags::PREFER_FAST_BUILD
            } else if compact {
                Flags::ALLOW_COMPACTION | Flags::PREFER_FAST_TRACE
            } else {
                Flags::PREFER_FAST_TRACE
            };
            (
                geometry
                    .geometry_type(vk::GeometryTypeKHR::TRIANGLES)
                    .flags(vk::GeometryFlagsKHR::OPAQUE)
                    .geometry(vk::AccelerationStructureGeometryDataKHR { triangles }),
                build.ty(Ty::BOTTOM_LEVEL).flags(flags),
                m.triangles,
            )
        }
        Layout::Scene(n) => {
            let instances = vk::AccelerationStructureGeometryInstancesDataKHR::default()
                .data(Addr { device_address: a });
            (
                geometry
                    .geometry_type(vk::GeometryTypeKHR::INSTANCES)
                    .geometry(vk::AccelerationStructureGeometryDataKHR { instances }),
                build
                    .ty(Ty::TOP_LEVEL)
                    .flags(Flags::ALLOW_UPDATE | Flags::PREFER_FAST_BUILD),
                n,
            )
        }
    }
}
impl VulkanRuntime {
    pub fn prepare_acceleration(
        &self,
        config: PoolConfig<'_>,
    ) -> Result<Option<AccelerationPool>, ExecutionError> {
        if !self.ray_query_enabled() {
            return Ok(None);
        }
        let device = self.external_device();
        let mut props = vk::PhysicalDeviceAccelerationStructurePropertiesKHR::default();
        let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut props);
        // SAFETY: The runtime enabled the extension on this live adapter.
        let formats = unsafe {
            device
                .instance()
                .get_physical_device_properties2(device.physical_device(), &mut properties);
            device.instance().get_physical_device_format_properties(
                device.physical_device(),
                vk::Format::R32G32B32_SFLOAT,
            )
        };
        if !formats
            .buffer_features
            .contains(vk::FormatFeatureFlags::ACCELERATION_STRUCTURE_VERTEX_BUFFER_KHR)
            || props.max_geometry_count == 0
            || props.max_per_stage_descriptor_acceleration_structures == 0
            || props.max_descriptor_set_acceleration_structures == 0
        {
            return Ok(None);
        }
        let alignment = u64::from(props.min_acceleration_structure_scratch_offset_alignment);
        let api = Device::new(device.instance(), device.device());
        let compact = !config.compact.is_empty();
        let owner = &self.owner;
        let pool = AccelerationPool::prepare(
            config,
            |layout| {
                let (geometry, info, count) = description(layout, compact, 0, 0);
                if u64::from(count)
                    > match layout {
                        Layout::Mesh(_) => props.max_primitive_count,
                        Layout::Scene(_) => props.max_instance_count,
                    }
                {
                    return Err(ExecutionError::invalid("AS exceeds device limits"));
                }
                let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
                // SAFETY: One geometry, same flags and formats as recording,
                // with a count bounding all builds of this class.
                unsafe {
                    api.get_acceleration_structure_build_sizes(
                        vk::AccelerationStructureBuildTypeKHR::DEVICE,
                        &info.geometries(&[geometry]),
                        &[count],
                        &mut sizes,
                    )
                }
                Ok(Sizes {
                    result: sizes.acceleration_structure_size,
                    scratch: sizes
                        .build_scratch_size
                        .max(sizes.update_scratch_size)
                        .checked_add(alignment)
                        .ok_or_else(|| ExecutionError::invalid("scratch overflow"))?,
                })
            },
            |bytes| {
                let scratch = DeviceBuffer::new(owner.clone(), bytes, "AS scratch")?;
                let aligned = address(device.device(), scratch.handle).next_multiple_of(alignment);
                let shared = Arc::new(Shared {
                    device: device.clone(),
                    api: api.clone(),
                    scratch,
                    aligned,
                    compact,
                });
                Ok(move |top, len, query| {
                    let buf = DeviceBuffer::allocate(
                        owner.clone(),
                        len,
                        "AS storage",
                        vk::BufferUsageFlags::ACCELERATION_STRUCTURE_STORAGE_KHR,
                    )?;
                    let ty = if top {
                        vk::AccelerationStructureTypeKHR::TOP_LEVEL
                    } else {
                        vk::AccelerationStructureTypeKHR::BOTTOM_LEVEL
                    };
                    let create = vk::AccelerationStructureCreateInfoKHR::default()
                        .buffer(buf.handle)
                        .ty(ty)
                        .size(len);
                    let error = |r| {
                        owner.device.observe_result(r);
                        RuntimeError::native("create AS storage/query", owner.device.name(), r)
                    };
                    // SAFETY: Dedicated full-range buffer at offset zero, typed
                    // for the level used in every build/copy into this slot.
                    let handle = unsafe { shared.api.create_acceleration_structure(&create, None) }
                        .map_err(error)?;
                    native_count(true);
                    let mut resident = Resident {
                        handle,
                        query: vk::QueryPool::null(),
                        api: shared.api.clone(),
                        buffer: buf,
                    };
                    let mut address = 0;
                    if !top {
                        // SAFETY: Every BLAS has AS storage and device-address usage.
                        address = unsafe {
                            shared.api.get_acceleration_structure_device_address(
                                &vk::AccelerationStructureDeviceAddressInfoKHR::default()
                                    .acceleration_structure(handle),
                            )
                        };
                    }
                    if query {
                        let info = vk::QueryPoolCreateInfo::default()
                            .query_count(1)
                            .query_type(vk::QueryType::ACCELERATION_STRUCTURE_COMPACTED_SIZE_KHR);
                        // SAFETY: One private query for each compactable slot.
                        resident.query =
                            unsafe { shared.device.device().create_query_pool(&info, None) }
                                .map_err(error)?;
                        native_count(true);
                    }
                    Ok(Native::Vulkan(Storage {
                        shared: shared.clone(),
                        resident: Arc::new(resident),
                        address,
                    }))
                })
            },
        )?;
        Ok(Some(pool))
    }
}
pub(super) fn check(owner: &Arc<MemoryOwner>, cmd: &Command) -> Result<(), RuntimeError> {
    match &cmd.dst.native {
        Native::Vulkan(s) if Arc::ptr_eq(owner, &s.shared.scratch.owner) && !cmd.submitted() => {
            Ok(())
        }
        _ => Err(RuntimeError::invalid(
            "incompatible or already submitted AS build",
        )),
    }
}
fn storage(native: &Native) -> &Storage {
    match native {
        Native::Vulkan(s) => s,
        #[cfg(all(feature = "d3d12", windows))]
        _ => unreachable!(),
    }
}
pub(super) fn record(c: &Command, cmd: vk::CommandBuffer, buffer: impl Fn(usize) -> vk::Buffer) {
    let dst = storage(&c.dst.native);
    let shared = &dst.shared;
    let d = shared.device.device();
    let src = c.src.as_ref().map(|s| storage(&s.native).resident.handle);
    let addr = |i| address(d, buffer(i));
    use vk::{AccessFlags2 as Access, PipelineStageFlags2 as Stage};
    let stage = Stage::ACCELERATION_STRUCTURE_BUILD_KHR;
    let read = Access::ACCELERATION_STRUCTURE_READ_KHR;
    let write = Access::ACCELERATION_STRUCTURE_WRITE_KHR;
    // SAFETY: Unique destinations and scratch are prepared to the queried
    // maxima. Input buffers are retained by graph reads. The queue orders
    // updates, compaction and scratch reuse, including across submissions.
    unsafe {
        if matches!(c.inputs, Inputs::Compact) {
            shared.api.cmd_copy_acceleration_structure(
                cmd,
                &vk::CopyAccelerationStructureInfoKHR::default()
                    .src(src.unwrap())
                    .dst(dst.resident.handle)
                    .mode(vk::CopyAccelerationStructureModeKHR::COMPACT),
            );
        } else {
            let (geometry, mut info, count) = match c.inputs {
                Inputs::Mesh {
                    layout,
                    vertices,
                    indices,
                } => description(
                    Layout::Mesh(layout),
                    shared.compact,
                    addr(vertices),
                    addr(indices),
                ),
                Inputs::Scene { instances, count } => {
                    description(Layout::Scene(count), false, addr(instances), 0)
                }
                _ => unreachable!(),
            };
            if let Some(source) = src {
                info = info
                    .src_acceleration_structure(source)
                    .mode(vk::BuildAccelerationStructureModeKHR::UPDATE);
            }
            // ash's slice helper allocates a Vec of range pointers. There is
            // exactly one geometry and one live range for this command.
            let geometries = [geometry];
            let info = info
                .geometries(&geometries)
                .dst_acceleration_structure(dst.resident.handle)
                .scratch_data(vk::DeviceOrHostAddressKHR {
                    device_address: shared.aligned,
                });
            let range =
                vk::AccelerationStructureBuildRangeInfoKHR::default().primitive_count(count);
            (shared.api.fp().cmd_build_acceleration_structures_khr)(
                cmd,
                1,
                &info,
                &std::ptr::from_ref(&range),
            );
        }
        let memory = vk::MemoryBarrier2::default()
            .src_stage_mask(stage)
            .src_access_mask(write | read)
            .dst_stage_mask(stage | Stage::COMPUTE_SHADER)
            .dst_access_mask(read | write);
        d.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().memory_barriers(&[memory]),
        );
        if let Some(output) = c.query {
            d.cmd_reset_query_pool(cmd, dst.resident.query, 0, 1);
            shared.api.cmd_write_acceleration_structures_properties(
                cmd,
                &[dst.resident.handle],
                vk::QueryType::ACCELERATION_STRUCTURE_COMPACTED_SIZE_KHR,
                dst.resident.query,
                0,
            );
            d.cmd_copy_query_pool_results(
                cmd,
                dst.resident.query,
                0,
                1,
                buffer(output),
                0,
                8,
                vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT,
            );
        }
    }
}
