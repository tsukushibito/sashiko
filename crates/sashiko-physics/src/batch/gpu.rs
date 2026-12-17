//! A single outstanding graph and one prepared result lease. Never block
//! for capacity. All copies and dependencies are declared to Renderer Core.
mod program;
mod transfer;

use super::{
    BatchError, Duration, GpuApi, Hit, IndependentBox, Limit, PhysicsError, PhysicsWorld, RayQuery,
};
use program::{BOX_BYTES, GROUPS, OUTPUT_BYTES, RAY_BYTES, SCENE_BYTES, THREADS};
use sashiko_renderer_core::{
    graph::{
        Binding, BindingResource, BufferDesc, BufferHandle, GraphCapacity, GraphError, GraphPool,
        PassHandle,
    },
    program::ManagedProgram,
    runtime::{
        ExecutionError, FrameId, ResourceClass, Runtime, RuntimeConfig, RuntimeLimits, WorkingSet,
    },
};
use transfer::Transfer;

impl From<GraphError> for BatchError {
    fn from(e: GraphError) -> Self {
        Self::Graph(e)
    }
}
impl From<ExecutionError> for BatchError {
    fn from(e: ExecutionError) -> Self {
        Self::Execution(e)
    }
}

pub(super) enum Target<'a> {
    Boxes(&'a mut [IndependentBox]),
    Rays {
        world: &'a PhysicsWorld,
        queries: &'a [RayQuery],
        out: &'a mut [Option<Hit>],
    },
}

struct Pending {
    frame: FrameId,
    pass: PassHandle,
    length: usize,
}

pub(super) struct Device {
    pub(super) runtime: Runtime,
    pool: GraphPool,
    program: [ManagedProgram; 2],
    transfer: Transfer,
    pending: Option<Pending>,
}

fn binding(binding: u32, buffer: BufferHandle, len: usize) -> Binding {
    Binding {
        group: 0,
        binding,
        resource: BindingResource::Buffer {
            buffer,
            offset: 0,
            size: len as u64,
        },
    }
}

fn configure(api: GpuApi, upload: usize, output: usize) -> Result<RuntimeConfig, BatchError> {
    let upload = upload as u64 + 4096;
    let output = output as u64 + 4096;
    match api {
        #[cfg(feature = "vulkan")]
        GpuApi::Vulkan => Ok(RuntimeConfig::Vulkan(
            sashiko_renderer_core::runtime::VulkanConfig {
                staging_bytes: upload.max(output),
                staging_ranges: 8,
                max_shader_bindings: 4,
                ..Default::default()
            },
        )),
        #[cfg(all(windows, feature = "d3d12"))]
        GpuApi::D3D12 => Ok(RuntimeConfig::D3D12(
            sashiko_renderer_core::runtime::D3D12Config {
                buffer_count: 3,
                max_buffer_bytes: upload,
                upload_bytes: upload,
                readback_bytes: output,
                scratch_bytes: 4096,
                ..Default::default()
            },
        )),
        #[cfg(not(all(windows, feature = "d3d12", feature = "vulkan")))]
        _ => Err(BatchError::Unavailable(api)),
    }
}

impl Device {
    pub(super) fn prepare(api: GpuApi, capacity: usize, rays: bool) -> Result<Self, BatchError> {
        if capacity > GROUPS as usize * THREADS {
            return Err(PhysicsError::Capacity(Limit::Batch).into());
        }
        let n = capacity.next_multiple_of(THREADS);
        let upload = (n * BOX_BYTES).max(if rays { SCENE_BYTES + n * RAY_BYTES } else { 0 });
        let config = configure(api, upload, n * OUTPUT_BYTES)?;
        let graph = GraphCapacity {
            resources: 3,
            passes: 4,
            accesses: 6,
            bindings: 3,
            draws: 1,
            raster_constant_words: Some(0),
            attachments: 1,
            dependencies: 4,
            initial_ranges: 4,
            name_bytes: 128,
            upload_bytes: upload,
            edges: 12,
            segments: 32,
            readers: 12,
        };
        let limits = RuntimeLimits {
            graph,
            frames: 1,
            results: 1,
            resource_capacity: 3,
            range_snapshots: 16,
            initialized_ranges_per_resource: 4,
            provenance_segments_per_resource: 8,
            max_direct_dispatches: None,
            index_prefixes_per_resource: 1,
        };
        let transfer = Transfer::new(n, rays)?;
        let program = [program::boxes(), program::rays()];
        let resources =
            [n * BOX_BYTES, n * OUTPUT_BYTES, SCENE_BYTES].map(|size| ResourceClass::Buffer {
                desc: BufferDesc { size: size as u64 },
                count: 1,
            });
        let runtime = Runtime::new(
            config,
            limits,
            WorkingSet {
                samplers: &[],
                resources: &resources[..if rays { 3 } else { 2 }],
                compute: &program[..if rays { 2 } else { 1 }],
                raster: &[],
            },
        )?;
        Ok(Self {
            runtime,
            pool: GraphPool::new(graph, 1)?,
            program,
            transfer,
            pending: None,
        })
    }
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn submit_boxes(&mut self, boxes: &[IndependentBox]) -> Result<(), BatchError> {
        self.transfer.boxes(boxes);
        self.submit(boxes.len(), false)
    }

    pub(super) fn submit_rays(
        &mut self,
        world: &PhysicsWorld,
        queries: &[RayQuery],
    ) -> Result<(), BatchError> {
        self.transfer.rays(world, queries)?;
        self.submit(queries.len(), true)
    }

    fn submit(&mut self, count: usize, rays: bool) -> Result<(), BatchError> {
        let n = count.next_multiple_of(THREADS);
        let stride = if rays { RAY_BYTES } else { BOX_BYTES };
        let bytes = n * stride;
        let length = n * OUTPUT_BYTES;
        let grid = [(n / THREADS) as u32, 1];
        let t = &mut self.transfer;
        t.input[count * stride..bytes].fill(0);
        let mut graph = self.pool.begin()?;
        let input = graph.buffer(
            "physics input",
            BufferDesc {
                size: t.input.len() as u64,
            },
        )?;
        let output = graph.buffer(
            "physics output",
            BufferDesc {
                size: t.output.len() as u64,
            },
        )?;
        graph.upload_buffer("set input", input, 0, &t.input[..bytes])?;
        if rays {
            let scene = graph.buffer(
                "shapes",
                BufferDesc {
                    size: SCENE_BYTES as u64,
                },
            )?;
            graph.upload_buffer("set shapes", scene, 0, &t.scene)?;
            graph.dispatch_buffer_grid(
                "ray casts",
                &self.program[1],
                &[
                    binding(0, scene, SCENE_BYTES),
                    binding(1, input, bytes),
                    binding(2, output, length),
                ],
                grid,
            )?;
        } else {
            graph.dispatch_buffer_grid(
                "box step",
                &self.program[0],
                &[binding(0, input, bytes), binding(1, output, length)],
                grid,
            )?;
        }
        let pass = graph.readback_buffer("get results", output, 0, length as u64)?;
        let compiled = graph.compile()?;
        let frame = self.runtime.submit(&compiled)?.id();
        self.pending = Some(Pending {
            frame,
            pass,
            length,
        });
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        timeout: Duration,
        target: Option<&mut Target<'_>>,
    ) -> Result<bool, BatchError> {
        let Some(p) = &self.pending else {
            // A failed readback has already consumed its completion. Retrying
            // that ticket must not appear to have published fresh results.
            return if target.is_none() {
                Ok(true)
            } else {
                Err(PhysicsError::NumericalFailure.into())
            };
        };
        let Some(mut completion) = self.runtime.wait_for_frame(p.frame, timeout)? else {
            return Ok(false);
        };
        let p = self.pending.take().unwrap();
        if let Some(target) = target {
            completion.readback_into(p.pass, &mut self.transfer.output[..p.length])?;
            self.transfer.publish(target)?;
        }
        Ok(true)
    }
}
