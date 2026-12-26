#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: sashiko_renderer::core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer::core::measurement::CountingAllocator::new(std::alloc::System);

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
fn main() -> sashiko_renderer::PipelineResult<()> {
    watercolor_lab::run()
}
#[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
fn main() -> sashiko_renderer::PipelineResult<()> {
    Err("enable vulkan or (on Windows) d3d12".into())
}
