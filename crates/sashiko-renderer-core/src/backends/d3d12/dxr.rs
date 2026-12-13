//! Immutable opaque triangle scenes for inline ray queries. All allocation,
//! building and waiting occurs at the explicit scene preparation boundary.
use super::{
    D3D12Runtime, D3D12RuntimeError as Error, DeviceOwner,
    bindings::*,
    frame::{NativeObject, object},
    resources::DeviceBuffer,
};
use crate::program::StaticRayQueryScene;
use std::{
    mem::ManuallyDrop,
    num::NonZeroU32,
    sync::Arc,
    time::{Duration, Instant},
};
use windows_core::Interface;

struct Acceleration {
    buffer: DeviceBuffer,
    _children: Vec<Arc<Acceleration>>,
    owner: Arc<DeviceOwner>,
}
// SAFETY: Only immutable, unmapped DEFAULT resources escape the synchronous
// build. D3D12 resources are free-threaded, including final COM release.
unsafe impl Send for Acceleration {}
// SAFETY: No write, map or update is exposed after GPU completion.
unsafe impl Sync for Acceleration {}

/// Reusable bottom-level structure in object space, with one triangle geometry.
#[derive(Clone)]
pub struct D3D12RayQueryMesh {
    data: Arc<Acceleration>,
    triangles: u32,
}

/// An opaque, unmasked placement. Hit records are addressed by adding the
/// local triangle index to the material offset (the 24-bit instance ID).
pub struct D3D12RayQueryInstance<'a> {
    pub mesh: &'a D3D12RayQueryMesh,
    pub material_offset: u32,
    /// Three row-major rows of the object-to-world affine transform.
    pub transform: [[f32; 4]; 3],
}

fn address(buffer: &DeviceBuffer) -> D3D12_GPU_VIRTUAL_ADDRESS {
    // SAFETY: All build operands are live, committed buffers.
    unsafe { buffer.raw().GetGPUVirtualAddress() }
}

impl D3D12Runtime {
    /// Query DXR tier 1.1 and SM 6.5 without excluding earlier runtimes
    /// from the ordinary compute fallback.
    pub fn supports_ray_query(&self) -> Result<bool, Error> {
        let owner = &self.device;
        owner.check_native_active()?;
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
        let mut model = D3D12_FEATURE_DATA_SHADER_MODEL {
            HighestShaderModel: D3D_SHADER_MODEL_6_5,
        };
        // SAFETY: Each initialized SDK type matches its feature identifier
        // and lives until the synchronous feature call returns.
        for (feature, ptr, size) in [
            (
                D3D12_FEATURE_D3D12_OPTIONS5,
                std::ptr::from_mut(&mut options).cast(),
                size_of_val(&options),
            ),
            (
                D3D12_FEATURE_SHADER_MODEL,
                std::ptr::from_mut(&mut model).cast(),
                size_of_val(&model),
            ),
        ] {
            // SAFETY: The closed table above pairs each tag with its exact storage.
            let result = unsafe { owner.raw.CheckFeatureSupport(feature, ptr, size as u32) };
            if let Err(err) = result.ok() {
                if err.code().0 as u32 == 0x80070057 {
                    return Ok(false);
                }
                return Err(owner.native("DXR CheckFeatureSupport", err));
            }
        }
        Ok(options.RaytracingTier >= D3D12_RAYTRACING_TIER_1_1
            && model.HighestShaderModel >= D3D_SHADER_MODEL_6_5)
    }

    /// Build a completed, reusable BLAS. This operation submits and waits.
    pub fn build_ray_query_mesh(
        &self,
        triangles: &[[[f32; 3]; 3]],
    ) -> Result<D3D12RayQueryMesh, Error> {
        if triangles.is_empty()
            || triangles.len() > 1 << 29
            || size_of_val(triangles) as u64 > super::resources::MAX_BUFFER_BYTES
            || triangles.iter().flatten().flatten().any(|v| !v.is_finite())
        {
            return Err(Error::invalid("invalid DXR triangle input"));
        }
        if !self.supports_ray_query()? {
            return Err(Error::unsupported("requires DXR 1.1 and SM 6.5"));
        }
        // SAFETY: Nested f32 arrays are contiguous, fully initialized and have
        // no padding. The upload copies these bytes before the borrow ends.
        let bytes = unsafe {
            std::slice::from_raw_parts(triangles.as_ptr().cast::<u8>(), size_of_val(triangles))
        };
        let upload = self.dxr_upload(bytes)?;
        let desc = D3D12_RAYTRACING_GEOMETRY_DESC {
            Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
            Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
            Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                    VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                    VertexCount: 3 * triangles.len() as u32,
                    VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                        StartAddress: address(&upload),
                        StrideInBytes: 12,
                    },
                    ..Default::default()
                },
            },
        };
        let data = self.build_acceleration(upload, Some(&desc), Vec::new())?;
        Ok(D3D12RayQueryMesh {
            data,
            triangles: triangles.len() as u32,
        })
    }

    /// Build a new, immutable TLAS over completed meshes. The old TLAS may
    /// still be in flight. No pipeline creation is needed to switch scenes.
    pub fn build_ray_query_scene(
        &self,
        instances: &[D3D12RayQueryInstance<'_>],
    ) -> Result<StaticRayQueryScene, Error> {
        if instances.is_empty() || instances.len() > 1 << 24 {
            return Err(Error::invalid("invalid DXR instance count"));
        }
        let mut data = Vec::with_capacity(instances.len() * 64);
        let mut children = Vec::with_capacity(instances.len());
        let mut bound = 0;
        for inst in instances {
            if !Arc::ptr_eq(&self.device, &inst.mesh.data.owner) {
                return Err(Error::wrong_owner("BLAS belongs to another D3D12 device"));
            }
            if inst.material_offset >= 1 << 24 || !invertible(inst.transform) {
                return Err(Error::invalid("invalid DXR transform or instance ID"));
            }
            // D3D12_RAYTRACING_INSTANCE_DESC: 48 bytes of transform, two
            // little-endian bitfield words and the referenced BLAS address.
            data.extend(
                inst.transform
                    .into_iter()
                    .flatten()
                    .flat_map(f32::to_le_bytes),
            );
            data.extend((inst.material_offset | 0xff00_0000).to_le_bytes());
            data.extend(0u32.to_le_bytes());
            data.extend(address(&inst.mesh.data.buffer).0.to_le_bytes());
            children.push(inst.mesh.data.clone());
            bound = bound.max(inst.material_offset + inst.mesh.triangles);
        }
        let upload = self.dxr_upload(&data)?;
        let tlas = self.build_acceleration(upload, None, children)?;
        Ok(StaticRayQueryScene::from_dxr(
            self.external_device(),
            address(&tlas.buffer).0,
            NonZeroU32::new(bound).unwrap(),
            tlas,
        ))
    }

    fn dxr_upload(&self, bytes: &[u8]) -> Result<DeviceBuffer, Error> {
        self.device.ensure_active()?;
        let upload = DeviceBuffer::new(&self.device, bytes.len() as u64, D3D12_HEAP_TYPE_UPLOAD)?;
        // SAFETY: Entirely initialize a fresh exclusive upload before GPU use.
        unsafe { upload.write(&self.device, bytes) }?;
        Ok(upload)
    }

    fn build_acceleration(
        &self,
        upload: DeviceBuffer,
        geometry: Option<&D3D12_RAYTRACING_GEOMETRY_DESC>,
        children: Vec<Arc<Acceleration>>,
    ) -> Result<Arc<Acceleration>, Error> {
        let owner = &self.device;
        let device: ID3D12Device5 = owner
            .raw
            .cast()
            .map_err(|e| owner.native("ID3D12Device5", e))?;
        let (kind, count, descs) = match geometry {
            Some(g) => (
                D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
                1,
                D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: g },
            ),
            None => (
                D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
                children.len() as u32,
                D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
                    InstanceDescs: address(&upload),
                },
            ),
        };
        let inputs = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: kind,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
            NumDescs: count,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: descs,
        };
        let mut sizes = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        // SAFETY: The tag selects exactly one live CPU geometry or the
        // GPU address of count contiguous, initialized instance records.
        unsafe { device.GetRaytracingAccelerationStructurePrebuildInfo(&inputs, &mut sizes) };
        if sizes.ResultDataMaxSizeInBytes == 0 {
            owner.check_native_active()?;
            return Err(Error::unsupported("no DXR prebuild size"));
        }
        let result = Arc::new(Acceleration {
            buffer: DeviceBuffer::acceleration(owner, sizes.ResultDataMaxSizeInBytes)?,
            _children: children,
            owner: owner.clone(),
        });
        let scratch = DeviceBuffer::storage(owner, sizes.ScratchDataSizeInBytes.max(256))?;
        let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            Inputs: inputs,
            DestAccelerationStructureData: address(&result.buffer),
            ScratchAccelerationStructureData: address(&scratch),
            ..Default::default()
        };
        // SAFETY: A new DIRECT allocator, open list and unarmed fence on
        // this runtime's live device are private to the build.
        let allocator: NativeObject<ID3D12CommandAllocator> =
            object(owner, "DXR allocator", || unsafe {
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            })?;
        // SAFETY: The allocator matches the command list and is not in use.
        let list: NativeObject<ID3D12GraphicsCommandList4> =
            object(owner, "DXR list", || unsafe {
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &*allocator, None)
            })?;
        // SAFETY: Start the private fence at zero and signal one exactly once.
        let fence: NativeObject<ID3D12Fence> = object(owner, "DXR fence", || unsafe {
            device.CreateFence(0, D3D12_FENCE_FLAG_NONE)
        })?;
        let mut before = D3D12_RESOURCE_STATE_COMMON;
        super::graph::transition(
            &list,
            scratch.raw(),
            &mut before,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        );
        let barrier = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER::default()),
            },
            ..Default::default()
        };
        // SAFETY: Upload GENERIC_READ includes NON_PIXEL_SHADER_RESOURCE.
        // Committed buffers have aligned, disjoint GPU addresses and sizes
        // from the exact inputs above. The result stays in AS state forever.
        // The global UAV barrier orders the build before TLAS/inline queries.
        unsafe {
            list.BuildRaytracingAccelerationStructure(&desc, None);
            list.ResourceBarrier(&[barrier]);
            list.Close()
        }
        .ok()
        .map_err(|e| owner.native("DXR Close", e))?;
        let command: ID3D12CommandList = list
            .cast()
            .map_err(|e| owner.native("DXR command list", e))?;
        {
            let _gate = owner
                .queue_gate
                .lock()
                .map_err(|_| Error::invalid("DXR queue lock poisoned"))?;
            owner.ensure_active()?;
            // SAFETY: The gate serializes submission and Signal. Retain all
            // owners until completion, including on a failed Signal.
            let signal = unsafe {
                owner.queue.ExecuteCommandLists(&[Some(command)]);
                owner.queue.Signal(&*fence, 1)
            }
            .ok();
            if let Err(err) = signal {
                owner.mark_stopped();
                // No completion proof. Keep every potentially in-flight owner
                // alive, including the device and referenced BLAS.
                std::mem::forget((result, upload, scratch, list, allocator, fence));
                return Err(owner.native("DXR Signal", err));
            }
        }
        let start = Instant::now();
        loop {
            // SAFETY: Live private fence, never reset or signalled by CPU.
            match unsafe { fence.GetCompletedValue() } {
                u64::MAX => return Err(owner.removed()),
                1.. => break,
                _ if start.elapsed() > Duration::from_secs(60) => {
                    owner.mark_stopped();
                    std::mem::forget((result, upload, scratch, list, allocator, fence));
                    return Err(Error::classified(
                        super::D3D12RuntimeErrorKind::DeviceUnavailable,
                        "DXR build timeout",
                    ));
                }
                _ => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        owner.check_native_active()?;
        Ok(result)
    }
}

fn invertible(transform: [[f32; 4]; 3]) -> bool {
    if transform.iter().flatten().any(|x| !x.is_finite()) {
        return false;
    }
    let [[a, b, c, _], [d, e, f, _], [g, h, i, _]] = transform;
    (a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)).is_normal()
}
