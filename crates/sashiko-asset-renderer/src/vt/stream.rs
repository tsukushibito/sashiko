//! Budgeted native streaming. Resources and provider lifetimes are scoped
//! to a plan. A stopped stream can be replaced at a setup boundary.
use crate::TextureFormat;
use sashiko_asset::vt::AtlasMapping;
#[cfg(feature = "metrics")]
mod metrics;
#[cfg(feature = "metrics")]
pub use metrics::{CacheUsage, Coverage, DebugView, FeedbackState};
mod generation;
pub use generation::{GpuPage, GpuPageProducer};
mod transfer;
mod worker;

use super::{
    AtlasLayout, LayerStack, PageFormat, PageKey, PageTable, PageTicket, PageView, Residency,
    Source, TexturePolicy,
};
use crate::invalid;
use sashiko_renderer_pbr::{
    PipelineResult,
    core::{
        capacity::{GraphRequirements, Preparation, ResourceClass, WorkingSet},
        graph::{GraphPool, ImageDesc, ImportImage},
        runtime::{FrameId, ManagedImage, Runtime},
    },
    material::{MaterialTexture, StreamingImage},
    passes::vt::{FeedbackSample, FeedbackTarget},
    pipeline::TransferQueue,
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
    entries: Vec<Image>,
    pools: Vec<std::ops::Range<usize>>,
    resident: u64,
    jobs: usize,
}
struct Image {
    generation: Option<generation::Generation>,
    pool: usize,
    source: Source,
    atlas: AtlasLayout,
}

pub trait RenderAtlas {
    fn image_desc(self) -> ImageDesc;
}
impl RenderAtlas for AtlasLayout {
    fn image_desc(self) -> ImageDesc {
        let [w, h] = self.extent();
        match self.pages().format() {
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
            pools: Vec::new(),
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
        let atlas = AtlasLayout::new(source.layout(), slots)?;
        let pool = self.reserve_pool(atlas, 1)?;
        let index = self.entries.len();
        self.entries.push(Image {
            generation: None,
            source,
            atlas,
            pool,
        });
        Ok(TextureId {
            plan: self.id,
            index,
        })
    }

    /// Give a group of UV2 charts independent feedback addresses and one
    /// physical allocation. The first slots pin each root, and the remaining
    /// slots follow actual screen coverage across the entire group.
    pub fn register_lightmaps(
        &mut self,
        sources: &[Source],
        slots: u16,
    ) -> io::Result<Vec<TextureId>> {
        if sources.len() > usize::from(slots) {
            return Err(invalid("too many streamed charts"));
        }
        let layouts = sources.iter().map(|s| s.layout()).collect::<Vec<_>>();
        let parts = AtlasLayout::lightmaps(&layouts, slots)?;
        let pool = self.reserve_pool(parts[0], sources.len())?;
        let first = self.entries.len();
        self.entries.extend(
            sources
                .iter()
                .cloned()
                .zip(parts)
                .map(|(source, atlas)| Image {
                    generation: None,
                    source,
                    atlas,
                    pool,
                }),
        );
        Ok((first..self.entries.len())
            .map(|index| TextureId {
                plan: self.id,
                index,
            })
            .collect())
    }

    fn reserve_pool(&mut self, atlas: AtlasLayout, count: usize) -> io::Result<usize> {
        let first = self.entries.len();
        if first + count > FeedbackTarget::MAX_OWNER as usize || self.jobs == 0 || self.jobs > 4095
        {
            return Err(invalid("invalid VT stream or queue capacity"));
        }
        let next = self
            .resident
            .checked_add(atlas.bytes() as u64)
            .ok_or_else(|| invalid("VT budget overflow"))?;
        let transfer =
            atlas.pages().bytes() + atlas.max_patches() * atlas.pages().format().block().1;
        if next > self.policy.resident_bytes || transfer as u64 > self.policy.transfer_bytes {
            return Err(invalid("insufficient VT atlas or transfer budget"));
        }
        let pool = self.pools.len();
        self.pools.push(first..first + count);
        self.resident = next;
        Ok(pool)
    }
    /// Each physical image exactly once, even if it holds several charts.
    pub fn images(&self) -> impl Iterator<Item = ImageDesc> + '_ {
        self.pools
            .iter()
            .map(|r| self.entries[r.start].atlas.image_desc())
    }
    pub fn resident_bytes(&self) -> u64 {
        self.resident
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Graph upload bytes for one batch, also available to initial uploads.
    pub fn batch_bytes(&self) -> u64 {
        let largest = self
            .entries
            .iter()
            .map(|e| {
                let l = e.atlas.pages();
                (l.bytes() + 2 * e.atlas.max_patches() * l.format().block().1) as u64
            })
            .max()
            .unwrap_or(0);
        self.policy.transfer_bytes.min(largest * self.jobs as u64)
    }

    /// Conservative native transfer staging per submission. Standard 128²
    /// tiles have pitches divisible by 256 even for BC1. A small custom tile
    /// may require padding on every row. Include placement/patch alignment.
    pub fn staging_bytes(&self) -> u64 {
        let Some(padding) = self
            .entries
            .iter()
            .map(|e| {
                let l = e.atlas.pages();
                let (edge, bytes) = l.format().block();
                let pitch = usize::from(l.side()) / edge * bytes;
                256usize.div_ceil(pitch)
            })
            .max()
        else {
            return 0;
        };
        self.batch_bytes() * padding as u64 + 512 * self.passes_per_job() as u64 * self.jobs as u64
    }
    fn passes_per_job(&self) -> usize {
        1 + 2 * self
            .entries
            .iter()
            .map(|e| e.atlas.max_patches())
            .max()
            .unwrap_or(0)
    }

    /// Reserve one bounded batch, including during initial atlas upload.
    pub fn prepare(&self, prep: &mut Preparation) -> PipelineResult<()> {
        if self.is_empty() {
            return Ok(());
        }
        for desc in self.images() {
            prep.add_working_set(WorkingSet {
                resources: &[ResourceClass::Image { desc, count: 1 }],
                ..Default::default()
            })?;
        }
        self.prepare_updates(prep)
    }

    /// A host that prepares the physical atlas images separately at load
    /// can keep just these reservations across later scene changes.
    pub fn prepare_updates(&self, prep: &mut Preparation) -> PipelineResult<()> {
        if self.is_empty() {
            return Ok(());
        }
        for image in &self.entries {
            if let Some(gpu) = &image.generation {
                for _ in 0..gpu.limit {
                    prep.reserve_transient_image(generation::GENERATED, gpu.output)?;
                    gpu.producer.prepare(prep)?;
                    prep.reserve_copy(generation::COPY)?;
                }
            }
        }
        let jobs = self.jobs;
        prep.add_graph_requirements(GraphRequirements {
            // Publish one finished batch while evicting and uploading
            // another, potentially across disjoint sets of physical pools.
            resources: 2 * jobs,
            passes: self.passes_per_job() * jobs,
            accesses: self.passes_per_job() * jobs,
            initial_ranges: 2 * jobs,
            upload_bytes: usize::try_from(self.batch_bytes())?,
            name_bytes: jobs * self.passes_per_job() * 64,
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
        self.load_on(&mut TransferQueue::new(rt, pool), timeout)
    }

    /// Initialize the same plan through the host's prepared transfer slots.
    pub fn load_on(
        self,
        queue: &mut TransferQueue<'_>,
        timeout: Duration,
    ) -> PipelineResult<Option<VirtualTextures>> {
        if self.is_empty() {
            return Ok(None);
        }
        let batch = self.batch_bytes();
        let mut pools = Vec::with_capacity(self.pools.len());
        let mut max_page = 0;
        let mut directory_bytes = 0;
        for range in self.pools {
            let first = range.start;
            let images = &self.entries[range];
            let atlas = images[0].atlas;
            directory_bytes += atlas.directory_bytes() as u64;
            let layouts = images.iter().map(|e| e.atlas.pages()).collect::<Vec<_>>();
            let table = PageTable::shared(&layouts, atlas.slots())?;
            let mut bytes = vec![0; atlas.bytes()];
            for entry in images {
                entry
                    .atlas
                    .initialize_member(entry.source.as_ref(), &mut bytes)?;
            }
            // A full-size scratch arena per frame would erase the savings
            // of a shared pool. Fill it in bounded strips before publication.
            let image =
                queue.upload_initial("VT atlas", atlas.image_desc(), &bytes, batch, timeout)?;
            if images[0].generation.is_none() {
                max_page = max_page.max(atlas.pages().bytes());
            }
            pools.push(Pool {
                generated: 0,
                mapping: AtlasMapping::new(atlas, self.jobs),
                first,
                table,
                live: StreamingImage::new(image.snapshot())?,
                image,
                destination: None,
            });
        }
        Ok(Some(VirtualTextures {
            plan: self.id,
            images: self.entries,
            pools,
            touched: Vec::with_capacity(2 * self.jobs),
            worker: (max_page > 0)
                .then(|| Worker::start(self.jobs))
                .transpose()?,
            capacity: self.jobs,
            free: (0..self.jobs)
                .map(|_| vec![0u8; max_page].into_boxed_slice())
                .collect(),
            ready: Vec::with_capacity(self.jobs),
            copying: Vec::with_capacity(self.jobs),
            pending: None,
            cursor: 0,
            budget: self.policy.transfer_bytes,
            #[cfg(feature = "metrics")]
            resident_limit: self.policy.resident_bytes,
            stats: StreamStats {
                directory_bytes,
                resident_bytes: self.resident,
                ..Default::default()
            },
        }))
    }
}

struct Pool {
    generated: usize,
    mapping: AtlasMapping,
    first: usize,
    destination: Option<sashiko_renderer_pbr::core::graph::ImageHandle>,
    table: PageTable,
    image: ManagedImage,
    live: StreamingImage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    pub directory_bytes: u64,
    pub resident_bytes: u64,
    pub transfer_bytes: u64,
    #[cfg(feature = "metrics")]
    pub worker_time: Duration,
    pub uploaded: u64,
    pub generated: u64,
    pub device_copy_bytes: u64,
    pub published: u64,
    pub evicted: u64,
    pub failed: u64,
    pub deferred: u64,
}

pub struct VirtualTextures {
    plan: u64,
    images: Vec<Image>,
    pools: Vec<Pool>,
    touched: Vec<usize>,
    worker: Option<Worker>,
    capacity: usize,
    free: Vec<Box<[u8]>>,
    ready: Vec<Job>,
    copying: Vec<(TextureId, PageTicket)>,
    pending: Option<FrameId>,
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
    pub fn table(&self, id: TextureId) -> io::Result<PageView<'_>> {
        let entry = &self.images[self.index(id)?];
        self.pools[entry.pool].table.view(entry.atlas.member())
    }
    pub fn snapshot(&self, id: TextureId) -> io::Result<&ImportImage> {
        Ok(self.pools[self.images[self.index(id)?].pool]
            .image
            .snapshot())
    }
    pub fn material_texture(&self, id: TextureId) -> PipelineResult<MaterialTexture> {
        self.material_planes(id, 1)
    }
    /// A custom graph layer resolves the atlas once for all its planes.
    /// Ordinary material slots still accept exactly one plane.
    pub fn material_planes(&self, id: TextureId, planes: u8) -> PipelineResult<MaterialTexture> {
        let image = &self.images[self.index(id)?];
        let l = image.atlas.pages();
        if !matches!(l.side(), 128 | 256) || l.gutter() != 4 || l.plane_count() != planes {
            return Err("incompatible virtual material layout".into());
        }
        Ok(MaterialTexture::virtual_image(
            self.pools[image.pool].live.clone(),
            l.repeat(),
            planes,
        )?)
    }
    pub fn bind_lightmap(
        &self,
        lighting: &mut sashiko_renderer_pbr::pipeline::ResidentBakedLighting,
        id: TextureId,
        placements: &[u32],
        flags: super::LightmapFlags,
    ) -> PipelineResult<()> {
        let image = &self.images[self.index(id)?];
        if image.atlas.pages().format() != PageFormat::Lightmap {
            return Err("expected a streamed surface lightmap".into());
        }
        Ok(lighting.add_virtual_surface(
            self.pools[image.pool].live.clone(),
            placements,
            image.atlas.directory(),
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
            id.index as u32 + 1,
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
        let n = self.pools[image.pool]
            .table
            .invalidate_where(next.changes_from(previous)?)?;
        image.source = next;
        Ok(n)
    }
    pub fn begin_requests(&mut self) {
        for pool in &mut self.pools {
            pool.table.begin_requests();
        }
    }
    pub fn prefetch(&mut self, id: TextureId, page: PageKey, priority: u32) -> io::Result<()> {
        let i = self.index(id)?;
        let entry = &self.images[i];
        self.pools[entry.pool]
            .table
            .request_in(entry.atlas.member(), page, priority)
    }
    /// Reject a mismatched or out-of-range feedback address before it can
    /// index CPU state. Caller associates the completion with this plan.
    pub fn address(&self, sample: FeedbackSample) -> Option<(TextureId, PageKey)> {
        let i = (sample.owner as usize).checked_sub(1)?;
        let l = self.images.get(i)?.atlas.pages();
        let [w, h] = l.page_dimensions(sample.mip)?;
        if sample.xy[0] as usize >= w || sample.xy[1] as usize >= h {
            return None;
        }
        Some((
            TextureId {
                plan: self.plan,
                index: i,
            },
            PageKey {
                mip: sample.mip,
                xy: sample.xy,
            },
        ))
    }
    pub fn feedback(
        &mut self,
        samples: impl IntoIterator<Item = FeedbackSample>,
    ) -> io::Result<()> {
        // Raster order frequently produces long runs of the same tile.
        // Validate and address each run once, preserving its screen weight.
        let mut samples = samples.into_iter().peekable();
        while let Some(sample) = samples.next() {
            let (id, key) = self
                .address(sample)
                .ok_or_else(|| invalid("out-of-range VT feedback"))?;
            let mut weight = 1u32;
            while samples.next_if_eq(&sample).is_some() {
                weight = weight.saturating_add(1);
            }
            self.prefetch(id, key, weight)?;
        }
        Ok(())
    }
    /// Fair round-robin across physical pools, weighted by screen coverage within a pool.
    pub fn dispatch(&mut self) -> io::Result<usize> {
        let mut count = 0;
        let mut misses = 0;
        while !self.free.is_empty() && misses < self.pools.len() {
            let at = self.cursor;
            self.cursor = (at + 1) % self.pools.len();
            let pool = &mut self.pools[at];
            if let Some(ticket) = pool.table.reserve() {
                let index = pool.first + ticket.member();
                let image = &self.images[index];
                let job = Job {
                    texture: TextureId {
                        plan: self.plan,
                        index,
                    },
                    ticket,
                    source: image.source.clone(),
                    bytes: self.free.pop().unwrap(),
                    payload: image.atlas.pages().bytes(),
                    failed: false,
                    #[cfg(feature = "metrics")]
                    elapsed: Duration::ZERO,
                };
                if image.generation.is_some() {
                    self.ready.push(job);
                } else {
                    self.worker.as_ref().expect("CPU producer").submit(job)?;
                }
                count += 1;
                misses = 0;
            } else {
                misses += 1
            }
        }
        Ok(count)
    }
    fn collect_reads(&mut self) -> io::Result<()> {
        let Some(worker) = &self.worker else {
            return Ok(());
        };
        while let Some(job) = worker.poll()? {
            #[cfg(feature = "metrics")]
            {
                self.stats.worker_time += job.elapsed;
            }
            let table = &mut self.pools[self.images[job.texture.index].pool].table;
            let current = table.ready_to_upload(job.ticket);
            if current && !job.failed {
                self.ready.push(job);
            } else {
                // A failed obsolete read must not delay its replacement.
                self.stats.failed += u64::from(job.failed && current);
                table.cancel(job.ticket, if job.failed && current { 8 } else { 0 });
                self.free.push(job.bytes);
            }
        }
        Ok(())
    }
    pub fn pending_frame(&self) -> Option<FrameId> {
        self.pending
    }
    pub fn has_work(&self) -> bool {
        self.pending.is_some() || !self.copying.is_empty() || self.free.len() < self.capacity
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_charts_reserve_one_image_and_only_one_transfer_batch() -> PipelineResult<()> {
        use crate::vt::{PageLayout, PageProducer};
        struct Chart(PageLayout);
        impl PageProducer for Chart {
            fn layout(&self) -> PageLayout {
                self.0
            }
            fn produce(&self, _: PageKey, _: &mut [u8]) -> io::Result<()> {
                panic!("preparation must not read pixels")
            }
        }
        let mut plan = VirtualPlan::new(
            TexturePolicy {
                resident_bytes: 32 << 20,
                transfer_bytes: 1 << 20,
                ..Default::default()
            },
            8,
        );
        let source: Source = Arc::new(Chart(PageLayout::image(
            [1024, 2048],
            PageFormat::Lightmap,
            [false; 2],
        )?));
        let group = vec![source; 4];
        assert!(plan.register_lightmaps(&group, 3).is_err());
        assert!(plan.register_lightmaps(&group, 160).is_err());
        assert!(plan.is_empty());
        assert_eq!(plan.staging_bytes(), 0);
        assert_eq!(plan.register_lightmaps(&group, 96)?.len(), 4);
        let mut prep = Preparation::new(std::num::NonZeroUsize::MIN);
        plan.prepare(&mut prep)?;
        assert_eq!(prep.resource_count()?, 1);
        assert_eq!(plan.images().count(), 1);
        assert_eq!(
            plan.resident_bytes(),
            plan.images().next().unwrap().byte_len().unwrap()
        );
        assert_eq!(prep.graph_requirements().upload_bytes, 1 << 20);
        assert!(plan.staging_bytes() < 2 << 20);
        Ok(())
    }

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
