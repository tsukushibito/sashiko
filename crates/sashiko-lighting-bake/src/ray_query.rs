//! Inline Vulkan traversal for static surface irradiance. The transport shader is shared
//! with the software path; the native resources are private to one synchronous bake.
#![allow(unsafe_code)]
mod device;
mod instances;
mod static_scene;
pub use instances::{OpaqueInstance, OpaqueInstanceScenes};
pub use static_scene::{
    PreparedOpaqueScene, build_opaque_ray_query_scene, prepare_opaque_ray_query_scene,
};
#[cfg(feature = "film")]
pub(crate) mod film;
mod geometry;
mod reflection;
use crate::{BakeScene, Lighting, SurfaceSample};
use ash::vk;
use device::{Buffer, Commands, Device, barrier};
use geometry::Acceleration;
pub(crate) use reflection::PlacementTracer;
pub use reflection::{ReflectionReadback, ReflectionTracer};
use sashiko_renderer::core::vulkan::{ValidationMonitor, VulkanRuntime};
use std::{error::Error, sync::Arc};
use vk::BufferUsageFlags as Usage;
use vk_mem::AllocationCreateFlags as Memory;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const BATCH: usize = 8192;

struct Pipeline {
    dev: Arc<Device>,
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        let d = self.dev.raw();
        // SAFETY: Exclusive ownership after all submitted work retires. Partial creation uses null handles.
        unsafe {
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
impl Pipeline {
    fn new(
        dev: &Arc<Device>,
        buffers: [&Buffer; 3],
        tlas: &Acceleration,
        shader: &'static [u8],
    ) -> Result<Self> {
        let mut p = Self {
            dev: dev.clone(),
            pipeline: vk::Pipeline::null(),
            layout: vk::PipelineLayout::null(),
            set_layout: vk::DescriptorSetLayout::null(),
            pool: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
        };
        let d = dev.raw();
        let types = [
            vk::DescriptorType::STORAGE_BUFFER,
            vk::DescriptorType::STORAGE_BUFFER,
            vk::DescriptorType::STORAGE_BUFFER,
            vk::DescriptorType::ACCELERATION_STRUCTURE_KHR,
        ];
        let bindings: Vec<_> = types
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(i as u32)
                    .descriptor_count(1)
                    .descriptor_type(t)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE)
            })
            .collect();
        // SAFETY: The checked-in shader and descriptor layouts agree. The owning struct cleans up on every error.
        unsafe {
            p.set_layout = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            p.layout = d.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&[p.set_layout]),
                None,
            )?;
            let sizes = [
                vk::DescriptorPoolSize {
                    ty: types[0],
                    descriptor_count: 3,
                },
                vk::DescriptorPoolSize {
                    ty: types[3],
                    descriptor_count: 1,
                },
            ];
            p.pool = d.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            p.set = d.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(p.pool)
                    .set_layouts(&[p.set_layout]),
            )?[0];
            let infos = buffers.map(|b| {
                [vk::DescriptorBufferInfo::default()
                    .buffer(b.handle)
                    .range(b.size)]
            });
            let handles = [tlas.handle];
            let mut as_info = vk::WriteDescriptorSetAccelerationStructureKHR::default()
                .acceleration_structures(&handles);
            let mut writes: Vec<_> = infos
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    vk::WriteDescriptorSet::default()
                        .dst_set(p.set)
                        .dst_binding(i as u32)
                        .descriptor_type(types[i])
                        .buffer_info(b)
                })
                .collect();
            writes.push(
                vk::WriteDescriptorSet::default()
                    .dst_set(p.set)
                    .dst_binding(3)
                    .descriptor_type(types[3])
                    .descriptor_count(1)
                    .push_next(&mut as_info),
            );
            d.update_descriptor_sets(&writes, &[]);
            let words: Vec<_> = shader
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_le_bytes)
                .collect();
            let module =
                d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(module)
                .name(c"main");
            let created = d.create_compute_pipelines(
                vk::PipelineCache::null(),
                &[vk::ComputePipelineCreateInfo::default()
                    .layout(p.layout)
                    .stage(stage)],
                None,
            );
            d.destroy_shader_module(module, None);
            p.pipeline = match created {
                Ok(v) => v[0],
                Err((partial, e)) => {
                    for item in partial {
                        d.destroy_pipeline(item, None);
                    }
                    return Err(e.into());
                }
            };
        }
        Ok(p)
    }
}
pub(super) struct Transport<const N: usize> {
    pub(super) execution: crate::BakeExecution,
    pipeline: Pipeline,
    commands: Commands,
    input: Buffer,
    output: Buffer,
    _world: Buffer,
    _tlas: Acceleration,
    _blas: Acceleration,
    dev: Arc<Device>,
    monitor: ValidationMonitor,
}
impl<const N: usize> Transport<N> {
    pub fn prepare(scene: &BakeScene, lights: [Lighting; N], samples: u32) -> Result<Option<Self>> {
        if samples == 0 || samples > 4096 {
            return Ok(None);
        }
        let shader =
            include_bytes!("../shaders/transport/generated/vulkan/bake_surface_rt.comp.spv");
        Self::prepare_scene(scene, lights, samples, shader)
    }
    fn prepare_scene<const S: usize>(
        scene: &BakeScene,
        lights: [Lighting; S],
        samples: u32,
        shader: &'static [u8],
    ) -> Result<Option<Self>> {
        let mut order: Vec<_> = (0..scene.triangles.len()).collect();
        order.sort_by_key(|&i| {
            scene.materials[scene.triangles[i].material]
                .alpha_cutoff
                .is_some()
        });
        let opaque = order.partition_point(|&i| {
            scene.materials[scene.triangles[i].material]
                .alpha_cutoff
                .is_none()
        });
        Self::prepare_kernel(
            order.iter().map(|&i| scene.triangles[i].positions),
            opaque,
            shader,
            |limit| Ok(crate::gpu::pack(scene, lights, samples, Some((&order, limit)))?.1),
        )
    }
    fn prepare_kernel(
        triangles: impl ExactSizeIterator<Item = [[f32; 3]; 3]>,
        opaque: usize,
        shader: &'static [u8],
        pack: impl FnOnce(u32) -> Result<Vec<u8>>,
    ) -> Result<Option<Self>> {
        let Some(runtime) =
            VulkanRuntime::try_new_ray_query(Default::default(), Default::default())?
        else {
            return Ok(None);
        };
        let monitor = runtime.validation_monitor();
        let execution =
            crate::BakeExecution::vulkan(&runtime, crate::BakeMethod::VulkanRayQuery, shader);
        let dev = Device::new(runtime.external_device())?;
        drop(runtime);
        let Some(alignment) = geometry::scratch_alignment(&dev, triangles.len(), 2, 1) else {
            return Ok(None);
        };
        let mut commands = Commands::new(&dev)?;
        // SAFETY: Physical device belongs to the retained Vulkan instance.
        let limits = unsafe {
            dev.host
                .instance()
                .get_physical_device_properties(dev.host.physical_device())
        }
        .limits;
        let pixels = pack(limits.max_storage_buffer_range)?;
        if pixels.is_empty() || pixels.len() as u64 > u64::from(limits.max_storage_buffer_range) {
            return Err("invalid ray query scene storage size".into());
        }
        let size = pixels.len() as u64;
        let world = Buffer::new(
            &dev,
            size,
            Usage::STORAGE_BUFFER | Usage::TRANSFER_DST,
            Memory::empty(),
        )?;
        {
            let mut staging = Buffer::new(
                &dev,
                size,
                Usage::TRANSFER_SRC,
                Memory::HOST_ACCESS_SEQUENTIAL_WRITE,
            )?;
            staging.write(&pixels)?;
            drop(pixels);
            commands.run(|cmd| {
                // SAFETY: Checked copy size spans both live, nonaliasing buffers.
                unsafe {
                    dev.raw().cmd_copy_buffer(
                        cmd,
                        staging.handle,
                        world.handle,
                        &[vk::BufferCopy::default().size(size)],
                    );
                }
                barrier(
                    &dev,
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::AccessFlags::SHADER_READ,
                );
            })?;
        }
        let (tlas, blas) = geometry::scene(&dev, &mut commands, triangles, opaque, alignment)?;
        let input = Buffer::new(
            &dev,
            BATCH as u64 * 32,
            Usage::STORAGE_BUFFER,
            Memory::HOST_ACCESS_SEQUENTIAL_WRITE,
        )?;
        let output = Buffer::new(
            &dev,
            BATCH as u64 * 32,
            Usage::STORAGE_BUFFER,
            Memory::HOST_ACCESS_RANDOM,
        )?;
        let pipeline = Pipeline::new(&dev, [&world, &input, &output], &tlas, shader)?;
        eprintln!("Baking with Vulkan Ray Query");
        Ok(Some(Self {
            execution,
            pipeline,
            commands,
            input,
            output,
            _world: world,
            _tlas: tlas,
            _blas: blas,
            dev,
            monitor,
        }))
    }
    pub fn trace(&mut self, jobs: &[SurfaceSample], values: &mut Vec<[[f32; 4]; N]>) -> Result<()> {
        self.trace_with_parameters(jobs, values, [0; 2])
    }

    fn trace_with_parameters(
        &mut self,
        jobs: &[SurfaceSample],
        values: &mut Vec<[[f32; 4]; N]>,
        parameters: [u32; 2],
    ) -> Result<()> {
        for chunk in jobs.chunks(BATCH) {
            let start = values.len();
            values.resize(start + chunk.len(), [[0.; 4]; N]);
            for first in (0..N).step_by(2) {
                let upload = self
                    .commands
                    .timing
                    .as_ref()
                    .map(|_| std::time::Instant::now());
                let mut bytes = Vec::with_capacity(chunk.len() * 32);
                let [position_w, normal_w] = if parameters == [0; 2] {
                    [0., first as f32]
                } else {
                    parameters.map(f32::from_bits)
                };
                for job in chunk {
                    for value in job
                        .position
                        .into_iter()
                        .chain([position_w])
                        .chain(job.normal)
                        .chain([normal_w])
                    {
                        bytes.extend_from_slice(&value.to_le_bytes());
                    }
                }
                self.input.write(&bytes)?;
                if let (Some(start), Some(t)) = (upload, &mut self.commands.timing) {
                    let elapsed = start.elapsed();
                    t.transfer += elapsed;
                    t.ray_query.upload += elapsed;
                    t.ray_query.receivers += chunk.len() as u64;
                }
                let p = &self.pipeline;
                self.commands.run(|cmd| {
                    // SAFETY: Descriptors are live; one workgroup per receiver reads/writes within the checked batch.
                    unsafe {
                        self.dev.raw().cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::COMPUTE,
                            p.pipeline,
                        );
                        self.dev.raw().cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::COMPUTE,
                            p.layout,
                            0,
                            &[p.set],
                            &[],
                        );
                        self.dev.raw().cmd_dispatch(cmd, chunk.len() as u32, 1, 1);
                    }
                    barrier(
                        &self.dev,
                        cmd,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::AccessFlags::SHADER_WRITE,
                        vk::PipelineStageFlags::HOST,
                        vk::AccessFlags::HOST_READ,
                    );
                })?;
                let readback = self
                    .commands
                    .timing
                    .as_ref()
                    .map(|_| std::time::Instant::now());
                for (record, raw) in values[start..]
                    .iter_mut()
                    .zip(self.output.read(bytes.len())?.as_chunks::<32>().0)
                {
                    for (key, rgba) in record[first..].iter_mut().zip(raw.as_chunks::<16>().0) {
                        *key = std::array::from_fn(|i| {
                            f32::from_le_bytes(rgba[i * 4..i * 4 + 4].try_into().unwrap())
                        });
                    }
                }
                if let (Some(start), Some(t)) = (readback, &mut self.commands.timing) {
                    let elapsed = start.elapsed();
                    t.transfer += elapsed;
                    t.ray_query.readback += elapsed;
                }
            }
        }
        Ok(())
    }
    pub fn enable_timing(&mut self) -> Result<()> {
        self.commands.enable_timing()
    }
    pub fn take_timing(&mut self) -> crate::lightmaps::DispatchTiming {
        self.commands
            .timing
            .replace(Default::default())
            .unwrap_or_default()
    }
    pub fn finish(self) -> Result<()> {
        let monitor = self.monitor.clone();
        drop(self);
        if !monitor.report().is_clean() {
            return Err(format!("Vulkan ray query validation: {:?}", monitor.report()).into());
        }
        Ok(())
    }
}

/// Synchronous offline dispatch with opaque triangle IDs in source order.
pub struct OpaqueSurfaceKernel(Transport<2>);

impl OpaqueSurfaceKernel {
    /// # Safety
    /// The trusted SPIR-V must satisfy Vulkan 1.3 and the compute descriptor ABI:
    /// packed read-only scene (0), two vec4s per receiver (1), two output vec4s
    /// per receiver (2), and the scene TLAS (3). For every receiver value, a
    /// workgroup must only access its own valid records and valid scene data.
    /// Its local size and shared storage must fit Vulkan's minimum compute limits.
    pub unsafe fn new(
        triangles: &[[[f32; 3]; 3]],
        data: Vec<u8>,
        shader: &'static [u8],
    ) -> Result<Self> {
        if triangles.len() > u32::MAX as usize / 3
            || triangles.iter().flatten().flatten().any(|v| !v.is_finite())
        {
            return Err("invalid opaque triangle buffer".into());
        }
        Transport::prepare_kernel(triangles.iter().copied(), triangles.len(), shader, |_| {
            Ok(data)
        })?
        .map(Self)
        .ok_or_else(|| "Vulkan ray query or required scene limits unavailable".into())
    }

    /// Dispatch a two-term surface estimator against the packed, textured bake scene.
    ///
    /// # Safety
    /// The shader must satisfy the descriptor, workgroup and access contracts of
    /// `new` and the ray-query scene table ABI in gpu::pack.
    pub unsafe fn from_scene(
        scene: &BakeScene,
        light: Lighting,
        samples: u32,
        shader: &'static [u8],
    ) -> Result<Self> {
        light.validate(scene)?;
        if !(1..=4096).contains(&samples) {
            return Err("unsupported path count".into());
        }
        Transport::prepare_scene(scene, [light], samples, shader)?
            .map(Self)
            .ok_or_else(|| "Vulkan ray query or required scene limits unavailable".into())
    }

    /// Pass two per-dispatch words in the unused position.w and normal.w lanes.
    pub fn sample_with_parameters(
        &mut self,
        points: &[SurfaceSample],
        parameters: [u32; 2],
    ) -> Result<Vec<[[f32; 4]; 2]>> {
        let mut output = Vec::with_capacity(points.len());
        self.0
            .trace_with_parameters(points, &mut output, parameters)?;
        Ok(output)
    }

    /// Start aggregate GPU, host wait and transfer timing for offline profiling.
    pub fn enable_timing(&mut self) -> Result<()> {
        if self.0.commands.timing.is_none() {
            self.0.enable_timing()?;
        }
        Ok(())
    }

    pub fn take_timing(&mut self) -> Option<crate::DispatchTiming> {
        self.0.commands.timing.as_mut().map(std::mem::take)
    }

    pub fn timing_enabled(&self) -> bool {
        self.0.commands.timing.is_some()
    }

    /// Live VMA allocations after acceleration structure build scratch has retired.
    pub fn allocation_bytes(&self) -> Result<u64> {
        self.0.dev.allocation_bytes()
    }

    pub fn sample(&mut self, points: &[SurfaceSample]) -> Result<Vec<[[f32; 4]; 2]>> {
        let mut output = Vec::with_capacity(points.len());
        self.0.trace(points, &mut output)?;
        Ok(output)
    }

    pub fn execution(&self) -> &crate::BakeExecution {
        &self.0.execution
    }

    pub fn finish(self) -> Result<()> {
        self.0.finish()
    }
}
