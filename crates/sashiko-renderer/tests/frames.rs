use sashiko_renderer::frames::FramesInFlight;
use std::num::NonZeroUsize;

#[test]
fn cancellation_leaves_the_only_slot_available() {
    let mut frames = FramesInFlight::<()>::new(NonZeroUsize::MIN).unwrap();
    assert_eq!(frames.limit(), 1);
    assert!(frames.try_reserve().is_some());
    assert!(frames.is_empty());
    assert!(frames.try_reserve().is_some());
    assert!(FramesInFlight::<()>::new(NonZeroUsize::MAX).is_err());
}

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "../examples/support/validation.rs"]
mod validation;

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOCATOR: sashiko_renderer_core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer_core::measurement::CountingAllocator::new(std::alloc::System);

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[test]
#[ignore = "requires the selected native GPUs"]
fn retire_only_the_accepted_draws_in_order() -> sashiko_renderer::PipelineResult<()> {
    use sashiko_renderer_core::{
        graph::{BufferDesc, GraphPool},
        runtime::{ResourceClass, Runtime, RuntimeConfig, WorkingSet},
    };
    use std::time::Duration;
    const WAIT: Duration = Duration::from_secs(15);
    for api in [
        #[cfg(feature = "vulkan")]
        RuntimeConfig::Vulkan(Default::default()),
        #[cfg(all(windows, feature = "d3d12"))]
        RuntimeConfig::D3D12(Default::default()),
    ] {
        let desc = BufferDesc { size: 4 };
        let mut runtime = Runtime::new(
            api,
            Default::default(),
            WorkingSet {
                resources: &[ResourceClass::Buffer { desc, count: 3 }],
                ..Default::default()
            },
        )?;
        let mut pool = GraphPool::new(Default::default(), 3)?;
        let mut frames = FramesInFlight::new(NonZeroUsize::new(2).unwrap())?;
        let mut render = |runtime: &mut Runtime, tag: u8| -> sashiko_renderer::PipelineResult<_> {
            let mut graph = pool.begin()?;
            let buffer = graph.buffer("tag", desc)?;
            graph.upload_buffer("set", buffer, 0, &[tag; 4])?;
            let read = graph.readback_buffer("get", buffer, 0, 4)?;
            Ok((runtime.submit(&graph.compile()?)?, read))
        };
        for cycle in 0..36 {
            #[cfg(feature = "memory-profiling")]
            let before = sashiko_renderer_core::measurement::Snapshot::now();
            // This older result belongs to another client of the runtime.
            let (other, external) = render(&mut runtime, 200)?;
            for tag in [cycle, cycle + 64] {
                let slot = frames.try_reserve().unwrap();
                let (receipt, read) = render(&mut runtime, tag)?;
                slot.accept(&receipt, read);
            }
            assert!(frames.try_reserve().is_none());
            let newest = frames.pending().next_back().unwrap();
            for tag in [cycle, cycle + 64] {
                let id = frames.pending().next().unwrap();
                assert_eq!(id == newest, tag != cycle);
                let (mut done, read) = frames.wait_next(&mut runtime, WAIT)?.unwrap();
                assert_eq!(id, done.id());
                let mut pixels = [0; 4];
                done.readback_into(read, &mut pixels)?;
                assert_eq!(pixels, [tag; 4]);
            }
            assert!(frames.wait_next(&mut runtime, Duration::ZERO)?.is_none());
            assert!(frames.is_empty());
            let mut retained = runtime.wait_for_frame(other.id(), WAIT)?.unwrap();
            let mut pixels = [0; 4];
            retained.readback_into(external, &mut pixels)?;
            assert_eq!(pixels, [200; 4]);
            drop(retained);
            drop(other);
            #[cfg(feature = "memory-profiling")]
            if cycle >= 4 {
                let change = sashiko_renderer_core::measurement::Snapshot::now().since(before);
                assert!(change.is_allocation_free(), "{change:?}");
            }
        }
        assert_eq!(runtime.pending_frames(), 0);
        validation::check_validation(runtime)?;
    }
    Ok(())
}
