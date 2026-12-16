//! Explicit execution policy for work that can be separated from the coupled
//! solver. CPU worlds never depend on the presence of a graphics adapter.
mod independent;

use crate::{Determinism, Hit, Limit, PhysicsError, PhysicsWorld, RayQuery};
pub use independent::IndependentBox;
use sashiko_jobs::SharedJobs;
use std::{fmt, time::Duration};

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
mod gpu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuApi {
    Vulkan,
    D3D12,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Cpu,
    /// Both floating-point rays and independent box motion use Compute.
    Gpu(GpuApi),
    /// CPU gameplay queries, GPU effects. The solver never reads the effects.
    Hybrid(GpuApi),
    /// Try available hybrid configurations at preparation, then CPU.
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchConfig {
    pub backend: Backend,
    pub determinism: Determinism,
    /// Maximum number of queries or independent boxes in one submission.
    pub capacity: usize,
}
impl Default for BatchConfig {
    fn default() -> Self {
        Self {
            backend: Backend::Cpu,
            determinism: Determinism::Local,
            capacity: 4096,
        }
    }
}

#[derive(Debug)]
pub enum BatchError {
    Physics(PhysicsError),
    Unavailable(GpuApi),
    UnsupportedDeterminism,
    /// An accepted submission still owns the single prepared result slot.
    Busy,
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    Graph(sashiko_renderer_core::graph::GraphError),
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    Execution(sashiko_renderer_core::runtime::ExecutionError),
}
impl From<PhysicsError> for BatchError {
    fn from(e: PhysicsError) -> Self {
        Self::Physics(e)
    }
}
impl fmt::Display for BatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "physics batch {self:?}")
    }
}
impl std::error::Error for BatchError {}

/// A prepared batch runner. Independent boxes and the authoritative world
/// stay caller-owned. Only an explicitly completed submission publishes data.
pub struct PhysicsBatch {
    config: BatchConfig,
    workers: Option<SharedJobs>,
    fallback: Option<BatchError>,
    queried: bool,
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    device: Option<Box<gpu::Device>>,
}

impl PhysicsBatch {
    pub fn prepare(config: BatchConfig) -> Result<Self, BatchError> {
        if config.capacity == 0 {
            return Err(PhysicsError::InvalidParameter.into());
        }
        if !config.determinism.supports_host() {
            return Err(BatchError::UnsupportedDeterminism);
        }
        let mut result = Self {
            config: BatchConfig {
                backend: Backend::Cpu,
                ..config
            },
            workers: None,
            fallback: None,
            queried: false,
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            device: None,
        };
        match config.backend {
            Backend::Cpu => {}
            Backend::Auto => {
                for api in [GpuApi::Vulkan, GpuApi::D3D12] {
                    match result.start_device(Backend::Hybrid(api), api) {
                        Ok(()) => break,
                        Err(error @ BatchError::Unavailable(_)) => {
                            result.fallback.get_or_insert(error);
                        }
                        Err(error) => result.fallback = Some(error),
                    }
                }
            }
            Backend::Gpu(api) | Backend::Hybrid(api) => result.start_device(config.backend, api)?,
        }
        Ok(result)
    }

    fn start_device(&mut self, backend: Backend, api: GpuApi) -> Result<(), BatchError> {
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        {
            self.device = Some(Box::new(gpu::Device::prepare(
                api,
                self.config.capacity,
                matches!(backend, Backend::Gpu(_)),
            )?));
            self.config.backend = backend;
            Ok(())
        }
        #[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
        {
            let _ = backend;
            Err(BatchError::Unavailable(api))
        }
    }

    /// Effective backend, including the decision made for Auto.
    pub fn config(&self) -> BatchConfig {
        self.config
    }

    /// Keep this monitor until after the batch has been dropped to include teardown.
    #[cfg(all(feature = "vulkan", feature = "development-validation"))]
    pub fn vulkan_monitor(&self) -> Option<sashiko_renderer_core::vulkan::ValidationMonitor> {
        Some(
            self.device
                .as_ref()?
                .runtime
                .as_vulkan()?
                .validation_monitor(),
        )
    }
    #[cfg(all(windows, feature = "d3d12", feature = "development-validation"))]
    pub fn d3d12_monitor(&self) -> Option<sashiko_renderer_core::d3d12::D3D12ValidationMonitor> {
        Some(
            self.device
                .as_ref()?
                .runtime
                .as_d3d12()?
                .validation_monitor(),
        )
    }

    /// Diagnostic estimate, queried separately from the measured tick.
    #[cfg(all(feature = "vulkan", feature = "memory-profiling"))]
    pub fn vulkan_memory(
        &self,
    ) -> Result<Option<sashiko_renderer_core::vulkan::MemoryStats>, BatchError> {
        self.device
            .as_ref()
            .and_then(|d| d.runtime.as_vulkan())
            .map(|v| {
                v.memory_stats()
                    .map_err(|e| BatchError::Execution(e.into()))
            })
            .transpose()
    }

    #[cfg(all(windows, feature = "d3d12", feature = "memory-profiling"))]
    pub fn d3d12_memory(
        &self,
    ) -> Result<Option<sashiko_renderer_core::d3d12::D3D12MemoryStats>, BatchError> {
        self.device
            .as_ref()
            .and_then(|d| d.runtime.as_d3d12())
            .map(|v| {
                v.memory_stats()
                    .map_err(|e| BatchError::Execution(e.into()))
            })
            .transpose()
    }
    /// A device failure bypassed by Auto. Prefer actual creation errors
    /// over an API that was not compiled for this target.
    pub fn fallback_reason(&self) -> Option<&BatchError> {
        self.fallback.as_ref()
    }
    /// For independent boxes. Rays use the worker team on the queried world.
    pub fn set_workers(&mut self, workers: Option<SharedJobs>) {
        self.workers = workers;
    }

    /// Call between completed ticks. No state transfer is needed after
    /// readback. An unsuccessful preparation leaves the previous runner intact.
    pub fn reconfigure(&mut self, backend: Backend, capacity: usize) -> Result<(), BatchError> {
        if self.busy() {
            return Err(BatchError::Busy);
        }
        if self.queried
            && self.config.determinism == Determinism::Local
            && backend != self.config.backend
            && (matches!(self.config.backend, Backend::Gpu(_))
                || matches!(backend, Backend::Gpu(_)))
        {
            return Err(BatchError::UnsupportedDeterminism);
        }
        let mut replacement = Self::prepare(BatchConfig {
            backend,
            capacity,
            ..self.config
        })?;
        replacement.workers = self.workers.clone();
        replacement.queried = self.queried;
        *self = replacement;
        Ok(())
    }

    fn busy(&self) -> bool {
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        if let Some(d) = &self.device {
            return d.busy();
        }
        false
    }
    fn check(&self, n: usize) -> Result<(), BatchError> {
        if self.busy() {
            return Err(BatchError::Busy);
        }
        if n > self.config.capacity {
            return Err(PhysicsError::Capacity(Limit::Batch).into());
        }
        Ok(())
    }

    /// Retire a GPU submission whose ticket was dropped. Duration::ZERO
    /// polls. A timeout leaves the slot busy, without publishing partial data.
    pub fn discard_pending(&mut self, timeout: Duration) -> Result<bool, BatchError> {
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        if let Some(d) = &mut self.device {
            return d.finish(timeout, None);
        }
        let _ = timeout;
        Ok(true)
    }

    pub fn rays<'a>(
        &'a mut self,
        world: &'a PhysicsWorld,
        queries: &'a [RayQuery],
        out: &'a mut [Option<Hit>],
    ) -> Result<PendingBatch<'a>, BatchError> {
        self.check(queries.len())?;
        if out.len() < queries.len() {
            return Err(PhysicsError::Capacity(Limit::Results).into());
        }
        if self.config.determinism == Determinism::CrossBackend
            || matches!(self.config.backend, Backend::Gpu(_))
                && (self.config.determinism == Determinism::CrossPlatform
                    || world.config().determinism == Determinism::CrossPlatform)
        {
            return Err(BatchError::UnsupportedDeterminism);
        }
        if queries.is_empty() {
            return Ok(PendingBatch::ready(self));
        }
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        if let Backend::Gpu(_) = self.config.backend {
            self.device.as_mut().unwrap().submit_rays(world, queries)?;
            self.queried = true;
            return Ok(PendingBatch {
                owner: self,
                target: Some(gpu::Target::Rays {
                    world,
                    queries,
                    out,
                }),
            });
        }
        world.rays(queries, out)?;
        self.queried = true;
        Ok(PendingBatch::ready(self))
    }

    pub fn advance<'a>(
        &'a mut self,
        boxes: &'a mut [IndependentBox],
    ) -> Result<PendingBatch<'a>, BatchError> {
        self.check(boxes.len())?;
        if boxes.is_empty() {
            return Ok(PendingBatch::ready(self));
        }
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        if let Some(d) = &mut self.device {
            d.submit_boxes(boxes)?;
            return Ok(PendingBatch {
                owner: self,
                target: Some(gpu::Target::Boxes(boxes)),
            });
        }
        if let Some(team) = &self.workers {
            team.with(|jobs| {
                jobs.scope(|s| {
                    s.for_each_chunk_mut(boxes, 64.try_into().unwrap(), |_, chunk| {
                        chunk.iter_mut().for_each(IndependentBox::advance);
                    })
                })
            });
        } else {
            boxes.iter_mut().for_each(IndependentBox::advance);
        }
        Ok(PendingBatch::ready(self))
    }
}

/// Borrows both inputs and results through publication, so the snapshot
/// queried by a GPU cannot be edited while its hits are being resolved.
/// CPU work completes inline. Dropping an unfinished GPU ticket cancels
/// publication; call PhysicsBatch::discard_pending to retire its storage.
#[must_use = "finish the batch before consuming results"]
pub struct PendingBatch<'a> {
    owner: &'a mut PhysicsBatch,
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    target: Option<gpu::Target<'a>>,
}

impl<'a> PendingBatch<'a> {
    fn ready(owner: &'a mut PhysicsBatch) -> Self {
        Self {
            owner,
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            target: None,
        }
    }
    pub fn backend(&self) -> Backend {
        self.owner.config.backend
    }

    /// Success is idempotent. Return false on timeout and poll this same
    /// ticket again. Never resubmit input while the ticket is pending.
    pub fn finish(&mut self, timeout: Duration) -> Result<bool, BatchError> {
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        if let Some(target) = &mut self.target {
            if !self
                .owner
                .device
                .as_mut()
                .unwrap()
                .finish(timeout, Some(target))?
            {
                return Ok(false);
            }
            self.target = None;
        }
        let _ = timeout;
        Ok(true)
    }
}
