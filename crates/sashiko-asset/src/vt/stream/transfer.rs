//! One batched transfer per update, never an implicit wait. Copy and
//! publication are separate so even a consumer observing the intermediate
//! revision can only address a fully uploaded page or a valid parent.
use super::*;
use sashiko_renderer::core::{
    capacity::CapacityRecovery,
    graph::{Graph, GraphCapacityKind, ImageHandle, ImageRegion},
    runtime::{FrameCompletion, FrameSubmission},
};

fn patch(
    graph: &mut Graph,
    image: ImageHandle,
    atlas: AtlasLayout,
    key: PageKey,
    value: u16,
) -> PipelineResult<usize> {
    let (edge, stride) = atlas.pages.format().block();
    graph.upload_image_region(
        "VT mapping",
        image,
        ImageRegion {
            mip_level: 0,
            origin: atlas.entry(key)?,
            extent: [edge as u32; 2],
        },
        &atlas.encode(value)[..stride],
    )?;
    Ok(stride)
}

fn try_submit(rt: &mut Runtime, g: Graph) -> PipelineResult<Option<FrameSubmission>> {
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
        self.phase = match self.phase {
            Phase::Copy(id) if id == completed.id() => Phase::Publish,
            Phase::Directory(id) if id == completed.id() => Phase::Idle,
            _ => return false,
        };
        true
    }
    /// Poll only this stream's submission. Call once per update before
    /// recording views so each material obtains the latest image revision.
    pub fn update(&mut self, rt: &mut Runtime, pool: &mut GraphPool) -> PipelineResult<()> {
        self.collect_reads()?;
        if let Some(id) = self.pending_frame() {
            let Some(done) = rt.wait_for_frame(id, Duration::ZERO)? else {
                return Ok(());
            };
            self.observe(&done);
        }
        if self.phase == Phase::Idle && self.ready.is_empty() {
            return Ok(());
        }
        let graph = match pool.begin() {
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
            self.pools[i].destination = None;
        }
        if self.phase == Phase::Publish {
            self.publish(rt, graph)
        } else {
            self.copy(rt, graph)
        }
    }

    fn copy(&mut self, rt: &mut Runtime, mut g: Graph) -> PipelineResult<()> {
        let mut bytes = 0;
        let mut count = 0;
        while count < self.ready.len() {
            let job = &self.ready[count];
            let asset = &self.images[job.texture.index];
            let ticket = job.ticket;
            let pool = &mut self.pools[asset.pool];
            if !pool.table.ready_to_upload(ticket) {
                pool.table.cancel(ticket, 0);
                self.free.push(self.ready.swap_remove(count).bytes);
                continue;
            }
            let l = asset.atlas.pages;
            let victim = pool.table.replacement(ticket);
            let size = l.bytes() + usize::from(victim.is_some()) * l.format().block().1;
            if bytes + size as u64 > self.budget {
                break;
            }
            let dst = pool.destination(&mut g, asset.pool, &mut self.touched)?;
            if let Some((member, old)) = victim {
                patch(&mut g, dst, self.images[pool.first + member].atlas, old, 0)?;
            }
            g.upload_image_region(
                "VT page",
                dst,
                ImageRegion {
                    mip_level: 0,
                    origin: asset.atlas.origin(ticket.slot()).unwrap(),
                    extent: l.extent(),
                },
                &job.bytes[..l.bytes()],
            )?;
            bytes += size as u64;
            count += 1;
        }
        if count == 0 {
            return Ok(());
        }
        let Some(receipt) = try_submit(rt, g)? else {
            self.stats.deferred += 1;
            return Ok(());
        };
        self.phase = Phase::Copy(receipt.id());
        self.stats.transfer_bytes += bytes;
        self.stats.uploaded += count as u64;
        for job in self.ready.drain(..count) {
            let table = &mut self.pools[self.images[job.texture.index].pool].table;
            self.stats.evicted += u64::from(table.victim(job.ticket).is_some());
            assert!(table.submitted(job.ticket));
            self.copying.push((job.texture, job.ticket));
            self.free.push(job.bytes);
        }
        self.refresh(rt)
    }

    fn publish(&mut self, rt: &mut Runtime, mut graph: Graph) -> PipelineResult<()> {
        let mut bytes = 0;
        for &(id, ticket) in &self.copying {
            let asset = &self.images[id.index];
            let pool = &mut self.pools[asset.pool];
            if !pool.table.can_publish(ticket) {
                continue;
            }
            let dst = pool.destination(&mut graph, asset.pool, &mut self.touched)?;
            bytes += patch(
                &mut graph,
                dst,
                asset.atlas,
                ticket.key(),
                ticket.slot() + 1,
            )?;
        }
        if bytes > 0 {
            let Some(receipt) = try_submit(rt, graph)? else {
                self.stats.deferred += 1;
                return Ok(());
            };
            self.phase = Phase::Directory(receipt.id());
            self.stats.transfer_bytes += bytes as u64;
            self.refresh(rt)?;
        } else {
            self.phase = Phase::Idle;
        }
        for (id, ticket) in self.copying.drain(..) {
            self.stats.published += u64::from(
                self.pools[self.images[id.index].pool]
                    .table
                    .completed(ticket),
            );
        }
        Ok(())
    }

    fn refresh(&mut self, rt: &Runtime) -> PipelineResult<()> {
        for &i in &self.touched {
            let asset = &mut self.pools[i];
            asset.image.refresh(rt)?;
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
