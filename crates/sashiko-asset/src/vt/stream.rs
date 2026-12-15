//! Budgeted native streaming. Resources and provider lifetimes are scoped
//! to a plan. A stopped stream can be replaced at a setup boundary.
#[cfg(feature = "metrics")]
mod metrics;
#[cfg(feature = "metrics")]
pub use metrics::{CacheUsage, Coverage, DebugView};
mod transfer;
mod worker;

use super::{
    AtlasLayout, LayerStack, PageFormat, PageKey, PageTable, PageTicket, Residency, Source,
    TexturePolicy,
};
use crate::invalid;
use sashiko_renderer::{
    core::{
        capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
        graph::{GraphPool, ImageDesc, ImportImage},
        runtime::{FrameId, ManagedImage, Runtime},
    },
    material::{MaterialTexture, StreamingImage},
    passes::vt::{FeedbackSample, FeedbackTarget},
    pipeline::PipelineResult,
};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use worker::{Job, Worker};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureId {
    plan: u64,
    index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureChoice {
    Resident,
    Mip,
    Virtual(TextureId),
}

impl TextureChoice {
    /// Resolve one PBR slot at an asset update. Only a conventional selection
    /// invokes the ordinary loader. The mip provider can reuse the previous
    /// version with Runtime::upload_texture_mips, then rebind on completion.
    pub fn bind(
        self,
        slot: crate::MaterialSlot,
        stream: Option<&VirtualTextures>,
        requested_mip: u32,
        ordinary: impl FnOnce(u32) -> PipelineResult<ImportImage>,
    ) -> PipelineResult<MaterialTexture> {
        if let Self::Virtual(id) = self {
            let stream = stream.ok_or("missing virtual texture stream")?;
            let PageFormat::Image(format) = stream.table(id)?.layout().format() else {
                return Err("cannot bind a lightmap as a material".into());
            };
            if format.is_srgb() != slot.is_srgb()
                || (format == crate::ImageBlobFormat::Bc5 && slot != crate::MaterialSlot::Normal)
            {
                return Err("virtual image does not match material slot".into());
            }
            return stream.material_texture(id);
        }
        let first = if self == Self::Mip { requested_mip } else { 0 };
        let image = ordinary(first)?;
        let end = image.desc().mip_levels;
        Ok(MaterialTexture::new(image, first..end)?)
    }
}

/// Resolve the game policy once. An empty plan creates no worker, no pool,
/// no additional descriptors and no native resource reservations.
pub struct VirtualPlan {
    id: u64,
    policy: TexturePolicy,
    entries: Vec<PlanEntry>,
    resident: u64,
    jobs: usize,
}
struct PlanEntry {
    source: Source,
    atlas: AtlasLayout,
}

impl AtlasLayout {
    pub fn image_desc(self) -> ImageDesc {
        let [w, h] = self.extent();
        match self.pages.format() {
            PageFormat::Image(f) => f.descriptor(w, h, 1),
            PageFormat::Lightmap => ImageDesc::rgba32_float(w, h),
        }
    }
}

impl VirtualPlan {
    pub fn new(policy: TexturePolicy, max_pending: usize) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .expect("VT plan id exhausted");
        Self {
            id,
            policy,
            entries: Vec::new(),
            resident: 0,
            jobs: max_pending,
        }
    }

    /// Open a VT pack only for selected assets. The fixed/Mip cases keep
    /// using ordinary material images and their existing streaming policy.
    pub fn select(
        &mut self,
        name: &str,
        slots: u16,
        open: impl FnOnce() -> io::Result<Source>,
    ) -> io::Result<TextureChoice> {
        match self.policy.resolve(name) {
            Residency::Resident => Ok(TextureChoice::Resident),
            Residency::Mip => Ok(TextureChoice::Mip),
            Residency::Virtual => self.register(open()?, slots).map(TextureChoice::Virtual),
        }
    }

    /// For an explicit virtual resource, such as a runtime-composited surface.
    pub fn register(&mut self, source: Source, slots: u16) -> io::Result<TextureId> {
        let layout = source.layout();
        if self.entries.len() >= 4095 || self.jobs == 0 || self.jobs > 4095 {
            return Err(invalid("invalid VT stream or queue capacity"));
        }
        let atlas = AtlasLayout::new(layout, slots)?;
        let next = self
            .resident
            .checked_add(atlas.bytes() as u64)
            .ok_or_else(|| invalid("VT budget overflow"))?;
        let transfer = layout.bytes() + layout.format().block().1;
        if next > self.policy.resident_bytes || transfer as u64 > self.policy.transfer_bytes {
            return Err(invalid("insufficient VT atlas or transfer budget"));
        }
        let id = TextureId {
            plan: self.id,
            index: self.entries.len(),
        };
        self.entries.push(PlanEntry { source, atlas });
        self.resident = next;
        Ok(id)
    }
    pub fn resident_bytes(&self) -> u64 {
        self.resident
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Add persistent images once and reserve room for a full upload at setup,
    /// or one bounded rectangle batch during streaming.
    pub fn prepare(&self, prep: &mut Preparation) -> PipelineResult<()> {
        if self.is_empty() {
            return Ok(());
        }
        let mut largest = 0;
        for entry in &self.entries {
            let desc = entry.atlas.image_desc();
            largest = largest.max(entry.atlas.bytes());
            prep.add_working_set(WorkingSet {
                resources: &[ResourceClass::Image { desc, count: 1 }],
                ..Default::default()
            })?;
        }
        let jobs = self.jobs;
        let batch = self
            .entries
            .iter()
            .map(|e| e.atlas.pages.bytes() + 16)
            .max()
            .unwrap()
            * jobs;
        prep.add_graph_requirements(GraphRequirements {
            resources: jobs,
            passes: 2 * jobs,
            accesses: 2 * jobs,
            initial_ranges: jobs,
            upload_bytes: largest
                .max(batch.min(usize::try_from(self.policy.transfer_bytes).unwrap_or(usize::MAX))),
            name_bytes: jobs * 128,
            ..Default::default()
        })?;
        Ok(())
    }

    /// Only the load boundary waits for permanently pinned roots. Prepare the
    /// plan's GPU classes first and keep them across pipeline reconfiguration.
    pub fn load(
        self,
        rt: &mut Runtime,
        pool: &mut GraphPool,
        timeout: Duration,
    ) -> PipelineResult<Option<VirtualTextures>> {
        if self.is_empty() {
            return Ok(None);
        }
        let mut images = Vec::with_capacity(self.entries.len());
        let mut max_page = 0;
        for entry in self.entries {
            let atlas = entry.atlas;
            let layout = atlas.pages;
            let table = PageTable::new(layout, atlas.slots)?;
            let bytes = atlas.initialize(entry.source.as_ref())?;
            let (frame, image) = rt.upload_texture(pool, "VT atlas", atlas.image_desc(), &bytes)?;
            rt.wait_for_frame(frame, timeout)?
                .ok_or("VT root upload timed out")?;
            max_page = max_page.max(layout.bytes());
            images.push(Image {
                source: entry.source,
                atlas,
                table,
                live: StreamingImage::new(image.snapshot())?,
                image,
            });
        }
        Ok(Some(VirtualTextures {
            plan: self.id,
            images,
            worker: Worker::start(self.jobs)?,
            capacity: self.jobs,
            free: (0..self.jobs)
                .map(|_| vec![0u8; max_page].into_boxed_slice())
                .collect(),
            ready: Vec::with_capacity(self.jobs),
            copying: Vec::with_capacity(self.jobs),
            phase: Phase::Idle,
            cursor: 0,
            budget: self.policy.transfer_bytes,
            #[cfg(feature = "metrics")]
            resident_limit: self.policy.resident_bytes,
            stats: StreamStats {
                resident_bytes: self.resident,
                ..Default::default()
            },
        }))
    }
}

struct Image {
    source: Source,
    atlas: AtlasLayout,
    table: PageTable,
    image: ManagedImage,
    live: StreamingImage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    pub resident_bytes: u64,
    pub transfer_bytes: u64,
    pub uploaded: u64,
    pub published: u64,
    pub evicted: u64,
    pub failed: u64,
    pub deferred: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Copy(FrameId),
    Publish,
    Directory(FrameId),
}
pub struct VirtualTextures {
    plan: u64,
    images: Vec<Image>,
    worker: Worker,
    capacity: usize,
    free: Vec<Box<[u8]>>,
    ready: Vec<Job>,
    copying: Vec<(TextureId, PageTicket)>,
    phase: Phase,
    cursor: usize,
    budget: u64,
    #[cfg(feature = "metrics")]
    resident_limit: u64,
    stats: StreamStats,
}

impl VirtualTextures {
    fn index(&self, id: TextureId) -> io::Result<usize> {
        if id.plan != self.plan {
            return Err(invalid("VT belongs to another revision"));
        }
        Ok(id.index)
    }
    pub fn table(&self, id: TextureId) -> io::Result<&PageTable> {
        Ok(&self.images[self.index(id)?].table)
    }
    pub fn snapshot(&self, id: TextureId) -> io::Result<&ImportImage> {
        Ok(self.images[self.index(id)?].image.snapshot())
    }
    pub fn material_texture(&self, id: TextureId) -> PipelineResult<MaterialTexture> {
        let image = &self.images[self.index(id)?];
        let l = image.atlas.pages;
        if (l.side(), l.gutter(), l.plane_count()) != (128, 4, 1) {
            return Err("incompatible virtual material layout".into());
        }
        Ok(MaterialTexture::virtual_image(
            image.live.clone(),
            l.repeat(),
        )?)
    }
    pub fn bind_lightmap(
        &self,
        lighting: &mut sashiko_renderer::pipeline::ResidentBakedLighting,
        id: TextureId,
        placements: &[u32],
        flags: super::LightmapFlags,
    ) -> PipelineResult<()> {
        let image = &self.images[self.index(id)?];
        if image.atlas.pages.format() != PageFormat::Lightmap {
            return Err("expected a streamed surface lightmap".into());
        }
        Ok(lighting.add_virtual_surface(
            image.live.clone(),
            placements,
            flags.rough_reflections,
            flags.directional_sky,
        )?)
    }
    pub fn stats(&self) -> StreamStats {
        self.stats
    }
    pub fn target(&self, id: TextureId) -> PipelineResult<FeedbackTarget> {
        let l = self.table(id)?.layout();
        Ok(FeedbackTarget::new(
            id.index as u16 + 1,
            l.pixels(),
            l.inner(),
            l.repeat(),
        )?)
    }
    /// Install a new immutable layer snapshot at a change boundary. Invalidate
    /// pending jobs carrying the prior pixels, even when they have completed
    /// on the worker but have not yet been consumed here. The root stays pinned.
    /// Retain previous revisions through their last outstanding read.
    pub fn revise(
        &mut self,
        id: TextureId,
        previous: &Arc<LayerStack>,
        next: Arc<LayerStack>,
    ) -> io::Result<usize> {
        let index = self.index(id)?;
        let image = &mut self.images[index];
        let old: Source = previous.clone();
        if !Arc::ptr_eq(&old, &image.source) {
            return Err(invalid("stale runtime texture revision"));
        }
        let dirty = next.changes_from(previous)?;
        for &key in &dirty {
            image.table.invalidate(key)?;
        }
        image.source = next;
        Ok(dirty.len())
    }
    pub fn begin_requests(&mut self) {
        for image in &mut self.images {
            image.table.begin_requests();
        }
    }
    pub fn prefetch(&mut self, id: TextureId, page: PageKey, priority: u32) -> io::Result<()> {
        let i = self.index(id)?;
        self.images[i].table.request(page, priority)
    }
    /// Reject a mismatched or out-of-range feedback address before it can
    /// index CPU state. Caller associates the completion with this plan.
    pub fn address(&self, sample: FeedbackSample) -> Option<(TextureId, PageKey)> {
        let i = usize::from(sample.owner).checked_sub(1)?;
        let l = self.images.get(i)?.atlas.pages;
        if sample.mip > l.root().mip {
            return None;
        }
        let [w, h] = l.dims(sample.mip);
        let n = usize::from(sample.index);
        if n >= w * h {
            return None;
        }
        Some((
            TextureId {
                plan: self.plan,
                index: i,
            },
            PageKey {
                mip: sample.mip,
                xy: [(n % w) as u16, (n / w) as u16],
            },
        ))
    }
    pub fn feedback(
        &mut self,
        samples: impl IntoIterator<Item = FeedbackSample>,
    ) -> io::Result<()> {
        for sample in samples {
            let (id, key) = self
                .address(sample)
                .ok_or_else(|| invalid("out-of-range VT feedback"))?;
            self.prefetch(id, key, 1)?;
        }
        Ok(())
    }
    /// Fair round-robin across textures, weighted by coverage inside each.
    pub fn dispatch(&mut self) -> io::Result<usize> {
        let mut count = 0;
        let mut misses = 0;
        while !self.free.is_empty() && misses < self.images.len() {
            let index = self.cursor;
            self.cursor = (index + 1) % self.images.len();
            let image = &mut self.images[index];
            if let Some(ticket) = image.table.reserve() {
                let job = Job {
                    texture: TextureId {
                        plan: self.plan,
                        index,
                    },
                    ticket,
                    source: image.source.clone(),
                    bytes: self.free.pop().unwrap(),
                    error: None,
                };
                self.worker.submit(job)?;
                count += 1;
                misses = 0;
            } else {
                misses += 1
            }
        }
        Ok(count)
    }
    fn collect_reads(&mut self) -> io::Result<()> {
        while let Some(job) = self.worker.poll()? {
            let table = &mut self.images[job.texture.index].table;
            if !table.ready_to_upload(job.ticket) || job.error.is_some() {
                let failed = job.error.is_some();
                self.stats.failed += u64::from(failed);
                table.cancel(job.ticket, if failed { 8 } else { 0 });
                self.free.push(job.bytes);
            } else {
                self.ready.push(job);
            }
        }
        Ok(())
    }
    pub fn pending_frame(&self) -> Option<FrameId> {
        match self.phase {
            Phase::Copy(id) | Phase::Directory(id) => Some(id),
            _ => None,
        }
    }
    pub fn has_work(&self) -> bool {
        self.phase != Phase::Idle || self.free.len() < self.capacity
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_maps_keep_their_loader_and_empty_plan_has_no_preparation_cost() {
        let mut plan = VirtualPlan::new(
            TexturePolicy {
                default: Residency::Mip,
                overrides: [("menu".into(), Residency::Resident)].into_iter().collect(),
                ..Default::default()
            },
            0,
        );
        assert_eq!(
            plan.select("menu", 0, || unreachable!()).unwrap(),
            TextureChoice::Resident
        );
        assert_eq!(
            plan.select("ground", 0, || unreachable!()).unwrap(),
            TextureChoice::Mip
        );
        assert_eq!(plan.resident_bytes(), 0);
        let mut prep = Preparation::new(std::num::NonZeroUsize::MIN);
        let before = prep.graph_requirements();
        plan.prepare(&mut prep).unwrap();
        assert_eq!(before, prep.graph_requirements());
        assert_eq!(prep.resource_count().unwrap(), 0);
    }
}
