//! GPU-based validation patches a graphics PSO on first bind. Do those
//! independent CPU operations in parallel on never-submitted DIRECT lists.
//! The actual frame still records and executes every validated command.

use super::{
    D3D12RuntimeError as Error,
    bindings::*,
    device::DeviceOwner,
    frame::{NativeObject, object},
    raster::RasterPipeline,
};
use crate::{graph::SampleCount, jobs::JobSystem, program::ManagedRasterProgram};
use std::{
    num::NonZeroUsize,
    sync::atomic::{AtomicU8, AtomicUsize, Ordering},
};

#[derive(Default)]
pub(super) struct FirstBind(AtomicU8);

impl FirstBind {
    const COLD: u8 = 0;
    const REQUESTED: u8 = 1;
    const READY: u8 = 2;

    pub(super) fn request(&self) {
        if self.0.load(Ordering::Relaxed) == Self::COLD {
            let _ = self.0.compare_exchange(
                Self::COLD,
                Self::REQUESTED,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }

    pub(super) fn requested(&self) -> bool {
        self.0.load(Ordering::Relaxed) == Self::REQUESTED
    }
}

struct Lane {
    list: NativeObject<ID3D12GraphicsCommandList>,
    allocator: NativeObject<ID3D12CommandAllocator>,
    error: Option<Error>,
}

// SAFETY: Each job exclusively owns one free-threaded allocator/list pair.
// No GPU submission or concurrent reset can reference these lists.
unsafe impl Send for Lane {}

impl Lane {
    fn new(owner: &DeviceOwner) -> Result<Self, Error> {
        // SAFETY: The fresh DIRECT allocator is private to this lane.
        let allocator: NativeObject<ID3D12CommandAllocator> =
            object(owner, "CreateCommandAllocator(GBV)", || unsafe {
                owner
                    .raw
                    .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            })?;
        // SAFETY: Matching device and list type, no previous recording.
        let list: NativeObject<ID3D12GraphicsCommandList> =
            object(owner, "CreateCommandList(GBV)", || unsafe {
                owner
                    .raw
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &*allocator, None)
            })?;
        // SAFETY: Newly created lists are open.
        unsafe { list.Close() }
            .ok()
            .map_err(|e| owner.native("Close(GBV)", e))?;
        Ok(Self {
            list,
            allocator,
            error: None,
        })
    }

    fn bind(&mut self, owner: &DeviceOwner, pipeline: &RasterPipeline) -> Result<(), Error> {
        #[cfg(feature = "memory-profiling")]
        crate::measurement::record_native(crate::measurement::NativeEvent::Reset, 1);
        // SAFETY: Never submitted. The previous recording was closed. Any
        // reset or close failure permanently disables reuse of this lane.
        unsafe {
            self.allocator
                .Reset()
                .ok()
                .map_err(|e| owner.native("Allocator reset(GBV)", e))?;
            #[cfg(feature = "memory-profiling")]
            crate::measurement::record_native(crate::measurement::NativeEvent::Reset, 1);
            self.list
                .Reset(&*self.allocator, None)
                .ok()
                .map_err(|e| owner.native("List reset(GBV)", e))?;
            self.list.SetPipelineState(&*pipeline.pipeline);
            self.list
                .Close()
                .ok()
                .map_err(|e| owner.native("Close(GBV)", e))?;
        }
        pipeline
            .first_bind
            .0
            .store(FirstBind::READY, Ordering::Relaxed);
        Ok(())
    }
}

pub(super) struct Warmup {
    team: JobSystem,
    lanes: Vec<Lane>,
    pending: Vec<usize>,
    failed: bool,
}

impl Warmup {
    pub(super) fn new(owner: &DeviceOwner, programs: usize) -> Result<Option<Self>, Error> {
        // Bound compiler memory and reserve one pair per participant. No
        // host jobs or diagnostic lists for a device without effective GBV.
        if !owner.monitor.gpu_validation() {
            return Ok(None);
        }
        let count = std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(8)
            .min(programs);
        if count < 2 {
            return Ok(None);
        }
        let Ok(team) = JobSystem::new(NonZeroUsize::new(count).unwrap()) else {
            return Ok(None);
        };
        let lanes = (0..count)
            .map(|_| Lane::new(owner))
            .collect::<Result<_, _>>()?;
        Ok(Some(Self {
            team,
            lanes,
            pending: Vec::with_capacity(programs),
            failed: false,
        }))
    }

    pub(super) fn create<'a>(
        &mut self,
        owner: &DeviceOwner,
        variants: impl Iterator<Item = (&'a ManagedRasterProgram, bool, SampleCount)>,
        out: &mut Vec<RasterPipeline>,
    ) -> Result<(), Error> {
        let mut results: Vec<_> = variants.map(|variant| (variant, None)).collect();
        self.team.scope(|scope| {
            scope.for_each_mut(&mut results, |((program, depth, samples), result)| {
                *result = Some(RasterPipeline::new(owner, program, *depth, *samples));
            })
        });
        for (_, result) in results {
            out.push(result.expect("joined graphics pipeline creation")?);
        }
        Ok(())
    }

    pub(super) fn prepare(
        &mut self,
        owner: &DeviceOwner,
        programs: &[RasterPipeline],
    ) -> Result<(), Error> {
        if self.failed {
            return Err(Error::invalid("GBV command list preparation failed"));
        }
        self.pending.clear();
        self.pending.extend(
            programs
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.first_bind.requested().then_some(i)),
        );
        if self.pending.is_empty() {
            return Ok(());
        }
        // Start the largest pixel shaders first. Avoid a barrier between
        // batches when a single shader takes much longer to patch.
        self.pending.sort_unstable_by_key(|&i| {
            std::cmp::Reverse(
                programs[i]
                    .managed
                    .dxil()
                    .and_then(|s| s.stages.fragment)
                    .map_or(0, |bytes| bytes.len()),
            )
        });
        let pending = &self.pending;
        let next = AtomicUsize::new(0);
        let count = self.lanes.len().min(pending.len());
        let lanes = &mut self.lanes[..count];
        self.team.scope(|scope| {
            scope.for_each_mut(lanes, |lane| {
                while let Some(&i) = pending.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(error) = lane.bind(owner, &programs[i]) {
                        lane.error = Some(error);
                        break;
                    }
                }
            })
        });
        if let Some(error) = lanes.iter_mut().find_map(|lane| lane.error.take()) {
            self.failed = true;
            return Err(error);
        }
        Ok(())
    }
}
