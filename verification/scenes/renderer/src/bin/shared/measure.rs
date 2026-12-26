//! Take diagnostics and serialize them outside the measured interval.
use sashiko_renderer_pbr::{PipelineResult, core::runtime::Runtime};
use serde_json::Value;

#[cfg(feature = "memory-profiling")]
use sashiko_renderer_pbr::core::measurement::{CountingAllocator, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOCATOR: CountingAllocator<std::alloc::System> =
    CountingAllocator::new(std::alloc::System);

pub struct Counters {
    #[cfg(feature = "memory-profiling")]
    before: Snapshot,
}

impl Counters {
    pub fn start() -> Self {
        Self {
            #[cfg(feature = "memory-profiling")]
            before: Snapshot::now(),
        }
    }

    pub fn finish(self) -> Value {
        #[cfg(feature = "memory-profiling")]
        {
            let delta = Snapshot::now().since(self.before);
            serde_json::json!({
                "allocation_free": delta.is_allocation_free(),
                "overflow":delta.overflowed,
                "rust":delta.rust.map(|v|v.calls),
                "vma_host":delta.vma_host.map(|v|v.calls),
                "native":delta.native,
            })
        }
        #[cfg(not(feature = "memory-profiling"))]
        Value::Null
    }
}

pub fn device(runtime: &Runtime) -> PipelineResult<Value> {
    #[cfg(feature = "vulkan")]
    if let Some(native) = runtime.as_vulkan() {
        let gpu = native.device_info();
        if gpu.device_type == "CPU" {
            return Err("physical GPU required".into());
        }
        let memory = native.memory_stats()?;
        return Ok(serde_json::json!({
            "device":gpu.name,"driver":gpu.driver_version_raw,
            "process_local_usage_bytes":memory.process_usage_bytes,
            "logical_bytes":memory.registered_logical_bytes,
            "raster_pipelines":memory.raster_pipelines,
            "compute_pipelines":memory.compute_pipelines,
            "vma_bytes":memory.vma_allocation_bytes,
            "upload_arena_bytes":memory.upload.capacity_bytes,
        }));
    }
    #[cfg(all(windows, feature = "d3d12"))]
    if let Some(native) = runtime.as_d3d12() {
        let gpu = native.device_info();
        let memory = native.memory_stats()?;
        return Ok(serde_json::json!({
            "device":gpu.name,"driver":gpu.driver_version,
            "process_local_usage_bytes":memory.process_local.map(|x|x.current_usage_bytes),
            "logical_bytes":memory.registered_logical_bytes,
            "raster_pipelines":memory.raster_pipelines,
            "compute_pipelines":memory.compute_pipelines,
            "committed_default_bytes":memory.committed.map(|m|m.default_heap.allocation_bytes),
            "upload_arena_bytes":memory.upload.capacity_bytes,
        }));
    }
    let _ = runtime;
    Err("unsupported backend".into())
}
