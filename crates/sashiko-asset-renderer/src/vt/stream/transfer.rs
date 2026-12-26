//! One batched transfer per update, never an implicit wait. Copy and
//! publication are separate so even a consumer observing the intermediate
//! revision can only address a fully uploaded page or a valid parent.
use super::*;
use sashiko_renderer_pbr::core::{
    capacity::CapacityRecovery,
    graph::{Graph, GraphCapacityKind, ImageHandle, ImageRegion},
    runtime::{FrameCompletion, FrameSubmission},
};

fn patch(
    graph: &mut Graph,
    image: ImageHandle,
    mapping: &mut AtlasMapping,
    atlas: AtlasLayout,
    key: PageKey,
    value: u16,
) -> PipelineResult<usize> {
    let (edge, stride) = atlas.pages().format().block();
    let patches = mapping.patches(atlas, key, value)?;
    let bytes = patches.len() * stride;
    for patch in patches {
        graph.upload_image_region(
            "VT mapping",
            image,
            ImageRegion {
                mip_level: 0,
                origin: patch.origin,
                extent: [edge as u32; 2],
            },
            &atlas.encode(patch.value)[..stride],
        )?;
    }
    Ok(bytes)
}

fn try_submit(rt: &mut TransferQueue<'_>, g: Graph) -> PipelineResult<Option<FrameSubmission>> {
    let plan = g.compile()?;
    match rt.submit(&plan) {
        Ok(frame) => Ok(Some(frame)),
        Err(error)
            if error.capacity().is_some_and(|c| {
                matches!(
                    c.recovery,
                    CapacityRecovery::Poll
                        | CapacityRecovery::ReleaseOwners
                        | CapacityRecovery::ReleaseResults
                )
            }) =>
        {
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

impl VirtualTextures {
    /// Hand back a completion consumed by a host-wide event loop. Other
    /// completions are left untouched. No frame counters stand in for a fence.
    pub fn observe(&mut self, completed: &FrameCompletion) -> bool {
        if self.pending != Some(completed.id()) {
            return false;
        }
        self.pending = None;
        true
    }
    /// Poll only this stream's submission. Call once per update before
    /// recording views so each material obtains the latest image revision.
    pub fn update(&mut self, rt: &mut Runtime, pool: &mut GraphPool) -> PipelineResult<()> {
        self.update_on(&mut TransferQueue::new(rt, pool))
    }
    /// As [Self::update], using the prepared slots of a window or other host.
    pub fn update_on(&mut self, queue: &mut TransferQueue<'_>) -> PipelineResult<()> {
        self.collect_reads()?;
        if let Some(id) = self.pending_frame() {
            let Some(done) = queue.wait(id, Duration::ZERO)? else {
                return Ok(());
            };
            self.observe(&done);
        }
        if self.copying.is_empty() && self.ready.is_empty() {
            return Ok(());
        }
        let mut graph = match queue.begin() {
            Ok(graph) => graph,
            Err(e)
                if e.capacity()
                    .is_some_and(|c| c.kind == GraphCapacityKind::Slots) =>
            {
                self.stats.deferred += 1;
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        // A rejected graph leaves scratch handles behind. Clear only pools
        // touched by that graph before building another one.
        for i in self.touched.drain(..) {
            self.pools[i].generated = 0;
            self.pools[i].mapping.rollback();
            self.pools[i].destination = None;
        }
        // Previously copied slots remain reserved until the graph has been
        // accepted. Their mappings and the next batch never alias. A full
        // queue can retry both without retiring or exposing a single slot.
        let mut bytes = self.publish(&mut graph)?;
        let count = self.copy(&mut graph, &mut bytes)?;
        if bytes > 0 {
            let Some(receipt) = try_submit(queue, graph)? else {
                self.stats.deferred += 1;
                return Ok(());
            };
            for &i in &self.touched {
                self.pools[i].mapping.accept();
            }
            self.pending = Some(receipt.id());
            self.stats.transfer_bytes += bytes;
        }
        for (id, ticket) in self.copying.drain(..) {
            self.stats.published += u64::from(
                self.pools[self.images[id.index].pool]
                    .table
                    .completed(ticket),
            );
        }
        self.stats.uploaded += count as u64;
        for job in self.ready.drain(..count) {
            let asset = &self.images[job.texture.index];
            if asset.generation.is_some() {
                self.stats.generated += 1;
                self.stats.device_copy_bytes += job.payload as u64;
            }
            let table = &mut self.pools[asset.pool].table;
            self.stats.evicted += u64::from(table.victim(job.ticket).is_some());
            assert!(table.submitted(job.ticket));
            self.copying.push((job.texture, job.ticket));
            self.free.push(job.bytes);
        }
        self.refresh(queue)
    }

    fn publish(&mut self, graph: &mut Graph) -> PipelineResult<u64> {
        let mut bytes = 0;
        for &(id, ticket) in &self.copying {
            let asset = &self.images[id.index];
            let pool = &mut self.pools[asset.pool];
            if !pool.table.can_publish(ticket) {
                continue;
            }
            let dst = pool.destination(graph, asset.pool, &mut self.touched)?;
            bytes += patch(
                graph,
                dst,
                &mut pool.mapping,
                asset.atlas,
                ticket.key(),
                ticket.slot() + 1,
            )? as u64;
        }
        Ok(bytes)
    }

    fn copy(&mut self, graph: &mut Graph, bytes: &mut u64) -> PipelineResult<usize> {
        let mut count = 0;
        let mut cursor = 0;
        while cursor < self.ready.len() {
            let job = &self.ready[cursor];
            let asset = &self.images[job.texture.index];
            let ticket = job.ticket;
            let pool = &mut self.pools[asset.pool];
            if !pool.table.ready_to_upload(ticket) {
                pool.table.cancel(ticket, 0);
                self.free.push(self.ready.swap_remove(cursor).bytes);
                continue;
            }
            if asset
                .generation
                .as_ref()
                .is_some_and(|gpu| pool.generated >= gpu.limit)
            {
                // A per-producer cap must not stall a different ready pool.
                cursor += 1;
                continue;
            }
            let l = asset.atlas.pages();
            let victim = pool.table.replacement(ticket);
            let size = l.bytes()
                + usize::from(victim.is_some()) * asset.atlas.max_patches() * l.format().block().1;
            if *bytes + size as u64 > self.budget {
                break;
            }
            let dst = pool.destination(graph, asset.pool, &mut self.touched)?;
            if let Some((member, old)) = victim {
                *bytes += patch(
                    graph,
                    dst,
                    &mut pool.mapping,
                    self.images[pool.first + member].atlas,
                    old,
                    0,
                )? as u64;
            }
            let origin = asset.atlas.origin(ticket.slot()).unwrap();
            let extent = l.extent();
            if let Some(gpu) = &asset.generation {
                let output = graph.image(generation::GENERATED, gpu.output)?;
                gpu.producer.record(
                    graph,
                    GpuPage {
                        key: ticket.key(),
                        layout: l,
                        revision: gpu.revision,
                        output,
                    },
                )?;
                graph.copy_image_region(
                    generation::COPY,
                    output,
                    ImageRegion {
                        mip_level: 0,
                        origin: [0, 0],
                        extent,
                    },
                    dst,
                    0,
                    origin,
                )?;
                pool.generated += 1;
            } else {
                graph.upload_image_region(
                    "VT page",
                    dst,
                    ImageRegion {
                        mip_level: 0,
                        origin,
                        extent,
                    },
                    &job.bytes[..l.bytes()],
                )?;
            }
            *bytes += l.bytes() as u64;
            self.ready.swap(cursor, count);
            cursor += 1;
            count += 1;
        }
        Ok(count)
    }

    fn refresh(&mut self, queue: &TransferQueue<'_>) -> PipelineResult<()> {
        for &i in &self.touched {
            let asset = &mut self.pools[i];
            queue.refresh(&mut asset.image)?;
            asset.live.publish(asset.image.snapshot())?;
        }
        Ok(())
    }
}

impl Pool {
    /// Import, export and refresh a shared atlas just once per submission.
    fn destination(
        &mut self,
        graph: &mut Graph,
        index: usize,
        touched: &mut Vec<usize>,
    ) -> PipelineResult<ImageHandle> {
        if let Some(handle) = self.destination {
            return Ok(handle);
        }
        let handle = graph.import_image("VT atlas", self.image.snapshot())?;
        graph.export_image(handle)?;
        self.destination = Some(handle);
        touched.push(index);
        Ok(handle)
    }
}
