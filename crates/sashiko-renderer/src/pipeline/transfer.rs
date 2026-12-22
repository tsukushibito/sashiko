//! Temporary access to the prepared asset submission slots between draws.
//! No ownership of the device, scene, presenter or their completion queues.
use crate::core::{
    graph::{CompiledGraph, Graph, GraphError, GraphPool, ImageDesc},
    runtime::{
        ExecutionError, FrameCompletion, FrameId, FrameSubmission, ManagedImage, Runtime,
        TextureUpload,
    },
};
use std::time::Duration;

/// Submit a separately budgeted stream on the rendering device. Only consume
/// IDs returned to this stream. Retire the last submission before changing
/// the working set, stopping profiling, or shutting down the stream.
pub struct TransferQueue<'a> {
    runtime: &'a mut Runtime,
    pool: &'a mut GraphPool,
}

impl<'a> TransferQueue<'a> {
    pub fn new(runtime: &'a mut Runtime, pool: &'a mut GraphPool) -> Self {
        Self { runtime, pool }
    }
    pub fn begin(&mut self) -> Result<Graph, GraphError> {
        self.pool.begin()
    }
    /// A completed transfer may still be pinned by the native recorder.
    /// Use this on a single-slot stream to defer work without waiting.
    pub fn is_idle(&mut self) -> bool {
        self.pool.is_idle()
    }
    pub fn submit(&mut self, plan: &CompiledGraph) -> Result<FrameSubmission, ExecutionError> {
        self.runtime.submit(plan)
    }
    pub fn wait(
        &mut self,
        id: FrameId,
        timeout: Duration,
    ) -> Result<Option<FrameCompletion>, ExecutionError> {
        self.runtime.wait_for_frame(id, timeout)
    }
    pub fn refresh(&self, image: &mut ManagedImage) -> Result<(), ExecutionError> {
        image.refresh(self.runtime)
    }
    /// Stage a bounded set of geometry changes with the same prepared
    /// submission slot used by image transfers. Collect the returned
    /// submission through this queue, just like an image upload.
    pub fn stream_meshes(
        &mut self,
        meshes: &mut crate::mesh::Meshes,
        selection: &[crate::mesh::MeshHandle],
        byte_budget: u64,
    ) -> Result<crate::mesh::MeshUploadProgress, crate::AssetPrepareError> {
        meshes.stream_gpu(self.runtime, self.pool, selection, byte_budget)
    }

    /// After consuming or dropping the graphs that reference the old
    /// versions, let the runtime retire them under its usual frame fences.
    pub fn collect_meshes(
        &mut self,
        meshes: &mut crate::mesh::Meshes,
    ) -> Result<(), ExecutionError> {
        meshes.collect_gpu(self.runtime)
    }
    /// Fill a registration at load time in bounded strips. Wait for each
    /// strip before reusing the same transfer capacity.
    pub fn upload_initial(
        &mut self,
        name: &str,
        desc: ImageDesc,
        bytes: &[u8],
        budget: u64,
        timeout: Duration,
    ) -> crate::PipelineResult<ManagedImage> {
        let mut upload = TextureUpload::new(desc);
        loop {
            let (frame, owner) =
                upload.submit_next(self.runtime, self.pool, name, bytes, budget)?;
            self.wait(frame, timeout)?
                .ok_or("initial texture upload timed out")?;
            if let Some(image) = owner {
                return Ok(image);
            }
        }
    }
}
