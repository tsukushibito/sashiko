//! Graph-native DXR 1.1 build, update and compact copy.
use super::{
    D3D12Runtime, D3D12RuntimeError as Error, DeviceOwner,
    bindings::*,
    frame::ExecutionSlot,
    graph::transition,
    resources::{DeviceBuffer, MAX_BUFFER_BYTES},
};
use crate::{
    acceleration::{AccelerationPool, Command, Inputs, Layout, Native, PoolConfig, Sizes},
    d3d12::D3D12ExternalDevice,
    program::StaticRayQueryScene,
    runtime::ExecutionError,
};
use std::{mem::ManuallyDrop, num::NonZeroU32, sync::Arc};
use windows_core::Interface;

struct Shared {
    device: D3D12ExternalDevice,
    scratch: DeviceBuffer,
    compact: bool,
}
pub(crate) struct Storage {
    shared: Arc<Shared>,
    buffer: DeviceBuffer,
}
// SAFETY: The DEFAULT resources are unmapped and free threaded. Mutations
// are scheduled only on the runtime's serialized queue with per-build barriers.
unsafe impl Send for Shared {}
// SAFETY: No CPU writes, mapping or concurrent host mutation are exposed.
unsafe impl Sync for Shared {}
// SAFETY: Storage is pinned and cannot be reacquired until every lease ends.
unsafe impl Send for Storage {}
// SAFETY: All execution uses the same queue. Final COM release is free threaded.
unsafe impl Sync for Storage {}

fn address(r: &ID3D12Resource) -> D3D12_GPU_VIRTUAL_ADDRESS {
    // SAFETY: Only live, committed buffers have their addresses taken.
    unsafe { r.GetGPUVirtualAddress() }
}
impl Storage {
    pub(crate) fn address(&self) -> u64 {
        address(self.buffer.raw()).0
    }
    pub(crate) fn scene(
        &self,
        bound: NonZeroU32,
        guard: Arc<dyn Send + Sync>,
    ) -> StaticRayQueryScene {
        StaticRayQueryScene::from_dxr(self.shared.device.clone(), self.address(), bound, guard)
    }
}
type Addr = D3D12_GPU_VIRTUAL_ADDRESS;
type Desc = D3D12_RAYTRACING_GEOMETRY_DESC;
type BuildInputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS;
type Data = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0;
/// Keep the temporary geometry pointer private to the synchronous API call.
fn inputs<R>(
    layout: Layout,
    compact: bool,
    a: Addr,
    b: Addr,
    run: impl FnOnce(BuildInputs) -> R,
) -> R {
    let update = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE
        | D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_BUILD;
    let geometry;
    let (kind, count, flags, data) = match layout {
        Layout::Mesh(m) => {
            geometry = Desc {
                Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
                Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
                Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                    Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                        VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                        VertexCount: m.vertices,
                        IndexFormat: DXGI_FORMAT_R32_UINT,
                        IndexCount: m.triangles * 3,
                        IndexBuffer: b,
                        VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                            StartAddress: a,
                            StrideInBytes: m.stride.into(),
                        },
                        ..Default::default()
                    },
                },
            };
            let flags = if m.deformable {
                update
            } else {
                D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE
                    | if compact {
                        D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_COMPACTION
                    } else {
                        0
                    }
            };
            (
                D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
                1,
                flags,
                Data {
                    pGeometryDescs: &geometry,
                },
            )
        }
        Layout::Scene(n) => (
            D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
            n,
            update,
            Data { InstanceDescs: a },
        ),
    };
    run(BuildInputs {
        Type: kind,
        Flags: flags,
        NumDescs: count,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: data,
    })
}

impl D3D12Runtime {
    pub fn prepare_acceleration(
        &self,
        config: PoolConfig<'_>,
    ) -> Result<Option<AccelerationPool>, ExecutionError> {
        if !self.supports_ray_query()? {
            return Ok(None);
        }
        let owner = &self.device;
        let device: ID3D12Device5 = owner
            .raw
            .cast()
            .map_err(|e| owner.native("ID3D12Device5", e))?;
        let compact = !config.compact.is_empty();
        let pool = AccelerationPool::prepare(
            config,
            |layout| {
                if let Layout::Mesh(m) = layout
                    && (m.triangles > 1 << 29
                        || u64::from(m.vertices) * u64::from(m.stride) > MAX_BUFFER_BYTES
                        || u64::from(m.triangles) * 12 > MAX_BUFFER_BYTES)
                {
                    return Err(ExecutionError::invalid("DXR mesh exceeds input limits"));
                }
                let mut info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
                inputs(
                    layout,
                    compact,
                    Default::default(),
                    Default::default(),
                    |input| {
                        // SAFETY: Device5 sees the same type, flags and formats as
                        // the build, with a valid CPU descriptor for this call.
                        unsafe {
                            device.GetRaytracingAccelerationStructurePrebuildInfo(&input, &mut info)
                        }
                    },
                );
                if info.ResultDataMaxSizeInBytes == 0 {
                    owner.check_native_active()?;
                    return Err(ExecutionError::invalid("invalid DXR prebuild size"));
                }
                Ok(Sizes {
                    result: info.ResultDataMaxSizeInBytes,
                    scratch: info
                        .ScratchDataSizeInBytes
                        .max(info.UpdateScratchDataSizeInBytes)
                        .max(256),
                })
            },
            |bytes| {
                let shared = Arc::new(Shared {
                    device: self.external_device(),
                    scratch: DeviceBuffer::storage(owner, bytes)?,
                    compact,
                });
                Ok(move |_, len, _| {
                    Ok(Native::Dxr(Storage {
                        shared: shared.clone(),
                        buffer: DeviceBuffer::acceleration(owner, len)?,
                    }))
                })
            },
        )?;
        Ok(Some(pool))
    }
}
fn operand(slot: &mut ExecutionSlot, i: usize, state: D3D12_RESOURCE_STATES) -> Addr {
    let index = slot.resource_map[i];
    let r = slot.buffers[index].raw();
    transition(&slot.list, r, &mut slot.states[index], state);
    address(r)
}
pub(super) fn record(
    slot: &mut ExecutionSlot,
    owner: &DeviceOwner,
    c: &Command,
) -> Result<(), Error> {
    let dst = match &c.dst.native {
        Native::Dxr(s) if s.shared.device.owns(owner) => s,
        _ => return Err(Error::wrong_owner("incompatible DXR build")),
    };
    let list: ID3D12GraphicsCommandList4 = slot
        .list
        .cast()
        .map_err(|e| owner.native("DXR graph list", e))?;
    let dest = address(dst.buffer.raw());
    let src = c
        .src
        .as_ref()
        .map(|s| D3D12_GPU_VIRTUAL_ADDRESS(s.address()));
    let scratch = dst.shared.scratch.raw();
    let mut state = D3D12_RESOURCE_STATE_COMMON;
    if matches!(c.inputs, Inputs::Compact) {
        // SAFETY: Both addresses belong to dedicated AS resources. The
        // destination was sized using this exact source's post-build result.
        unsafe {
            list.CopyRaytracingAccelerationStructure(
                dest,
                src.unwrap(),
                D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_COMPACT,
            )
        }
    } else {
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let (layout, a, b) = match c.inputs {
            Inputs::Mesh {
                layout,
                vertices,
                indices,
            } => (
                Layout::Mesh(layout),
                operand(slot, vertices, read),
                operand(slot, indices, read),
            ),
            Inputs::Scene { instances, count } => (
                Layout::Scene(count),
                operand(slot, instances, read),
                Default::default(),
            ),
            _ => unreachable!(),
        };
        transition(
            &list,
            scratch,
            &mut state,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        );
        let post = c.query.map(
            |i| D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
                DestBuffer: operand(slot, i, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
                InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_COMPACTED_SIZE,
            },
        );
        inputs(layout, dst.shared.compact, a, b, |mut input| {
            if src.is_some() {
                input.Flags |= D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE;
            }
            let build = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                Inputs: input,
                DestAccelerationStructureData: dest,
                SourceAccelerationStructureData: src.unwrap_or_default(),
                ScratchAccelerationStructureData: address(scratch),
            };
            // SAFETY: The prepared inputs and disjoint result and scratch
            // ranges are retained by the graph and slot until fence retirement.
            unsafe {
                list.BuildRaytracingAccelerationStructure(
                    &build,
                    post.as_ref().map(std::slice::from_ref),
                )
            }
        });
    }
    let barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER::default()),
        },
        ..Default::default()
    };
    // SAFETY: A global UAV barrier orders AS writes before subsequent builds
    // and inline queries. Scratch returns to its initial state after each use.
    unsafe { list.ResourceBarrier(&[barrier]) }
    transition(&list, scratch, &mut state, D3D12_RESOURCE_STATE_COMMON);
    Ok(())
}
