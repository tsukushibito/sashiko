//! Static habitat composition in a bounded native VT. Dynamic water,
//! parallax, canopy and lighting remain consumers of the current frame.
use super::{Lens, Result, TerrainDetail, WAIT, WindowRenderer, textures::Texture};
use sashiko_asset::vt::{PageKey, PageLayout, PageProducer, TexturePolicy};
use sashiko_asset_renderer::vt::{
    GpuPage, GpuPageProducer, StreamStats, TextureId, VirtualPlan, VirtualTextures,
};
use sashiko_renderer::{
    core::{capacity::Preparation, graph::Graph, runtime::ManagedImage},
    material::MaterialTexture,
    passes::ground::{self, CoverProgram, CoverSources},
    pipeline::TransferQueue,
};
use std::{
    io,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
mod chart;
mod demand;
use demand::View;
#[cfg(feature = "frame-profiling")]
use sashiko_renderer::core::profiling::trace;

const SLOTS: usize = 512;
// At 256 KiB per page, leave the last 256 KiB of the 3 MiB transfer
// budget for publishing mappings and removing evicted entries.
const BATCH: usize = 11;

struct Producer {
    layout: PageLayout,
    program: CoverProgram,
    sources: OnceLock<CoverSources>,
}

impl PageProducer for Producer {
    fn layout(&self) -> PageLayout {
        self.layout
    }
    fn produce(&self, page: PageKey, bytes: &mut [u8]) -> io::Result<()> {
        // Revision zero is private. Replace it with a GPU-generated root
        // before binding the atlas, so CPU and GPU never disagree on a mip.
        if page != self.layout.root() || bytes.len() != self.layout.bytes() {
            return Err(io::Error::other("unexpected ground placeholder"));
        }
        bytes.fill(0);
        Ok(())
    }
}
impl GpuPageProducer for Producer {
    fn prepare(&self, p: &mut Preparation) -> Result<()> {
        Ok(self.program.prepare(p)?)
    }
    fn record(&self, g: &mut Graph, page: GpuPage) -> Result<()> {
        let sources = self.sources.get().ok_or("missing ground inputs")?;
        let pixels = self.layout.pixels().map(|n| (n >> page.key.mip).max(1));
        Ok(self
            .program
            .record(g, sources, page.key.xy, pixels, page.output)?)
    }
}
pub(super) struct Plan {
    pub hybrid: bool,
    producer: Arc<Producer>,
    plan: VirtualPlan,
    id: TextureId,
    chart: chart::Chart,
    preparation: Duration,
    cells: [u32; 2],
    view: View,
}

impl Plan {
    pub fn new(
        detail: &TerrainDetail,
        rate: u32,
        program: CoverProgram,
        lens: Lens,
        extent: [u32; 2],
        hybrid: bool,
    ) -> Result<Self> {
        let start = Instant::now();
        let grid = detail.base().grid();
        let cells = grid.dimensions().map(|n| (n - 1) as u32);
        let tiles = cells.map(|n| {
            (f64::from(n) * f64::from(grid.spec().spacing_mm) * f64::from(rate) / 120000.).ceil()
                as u32
        });
        let layout = PageLayout::new(tiles, 128, 4, ground::PLANES)?;
        let producer = Arc::new(Producer {
            layout,
            program,
            sources: OnceLock::new(),
        });
        let mut plan = VirtualPlan::new(
            TexturePolicy {
                resident_bytes: 256 << 20,
                transfer_bytes: 3 << 20,
                ..Default::default()
            },
            BATCH,
        );
        let id = plan.register_gpu(
            producer.clone(),
            SLOTS.min(layout.page_count()) as u16,
            BATCH,
        )?;
        Ok(Self {
            producer,
            hybrid,
            plan,
            id,
            chart: chart::Chart::build(detail)?,
            preparation: start.elapsed(),
            cells,
            view: View::new(detail, lens, extent, hybrid),
        })
    }
    pub fn prepare(&self, prep: &mut Preparation) -> Result<()> {
        self.plan.prepare_updates(prep)
    }

    pub fn load(
        self,
        renderer: &mut WindowRenderer,
        inputs: [Texture; 2],
        weights: &ManagedImage,
        details: &ManagedImage,
    ) -> Result<(Pages, [ManagedImage; 2])> {
        let start = Instant::now();
        // Reserve after any foliage uploads that replace asset capacity.
        renderer.prepare_initial_images(
            self.plan
                .images()
                .chain([self.chart.desc])
                .chain(inputs.iter().map(|src| src.desc)),
        )?;
        let mut queue = renderer.transfer_queue()?;
        let mut upload = |src: Texture| {
            queue.upload_initial(
                "ground source",
                src.desc,
                &src.data,
                self.plan.batch_bytes(),
                WAIT,
            )
        };
        let [a, b] = inputs;
        let color = upload(a)?;
        let relief = upload(b)?;
        let chart = queue.upload_initial(
            "ground chart",
            self.chart.desc,
            &self.chart.data,
            self.plan.batch_bytes(),
            WAIT,
        )?;
        let chart_bytes = self.chart.data.len();
        drop(self.chart.data);
        self.producer
            .sources
            .set(CoverSources {
                color: color.snapshot().clone(),
                relief: relief.snapshot().clone(),
                weights: weights.snapshot().clone(),
                details: details.snapshot().clone(),
                lattice: chart.snapshot().clone(),
                cells: self.cells,
            })
            .map_err(|_| "ground input already loaded")?;
        let layout = self.producer.layout;
        let mut stream = self
            .plan
            .load_on(&mut queue, WAIT)?
            .ok_or("empty ground VT")?;
        stream.revise_gpu(self.id, |k| k == layout.root())?;
        let mut pages = Pages {
            stream,
            id: self.id,
            layout,
            _chart: chart,
            hybrid: self.hybrid,
            view: None,
            requested: None,
            cooldown: false,
            stats: Default::default(),
            #[cfg(feature = "frame-profiling")]
            issued: None,
        };
        pages.request(self.view)?;
        // Only load waits. At most one batch per slot, plus publication.
        for _ in 0..SLOTS + 2 {
            pages.collect(&mut queue, WAIT)?;
            if pages.stream.dispatch()? == 0 && !pages.stream.has_work() {
                if pages.stream.stats().published == 0 {
                    return Err("ground root not published".into());
                }
                pages.stats = GroundPageStats {
                    setup_time: self.preparation + start.elapsed(),
                    chart_bytes,
                    ..Default::default()
                };
                return Ok((pages, [color, relief]));
            }
            pages.stream.update_on(&mut queue)?;
        }
        Err("ground VT warmup did not converge".into())
    }
}

/// Completed stream submissions are separate from the draw's GPU interval.
#[derive(Clone, Copy, Debug, Default)]
pub struct GroundPageStats {
    pub stream: StreamStats,
    /// Elapsed time preparing the plan and chart, uploading immutable
    /// inputs and warming the stream, including transfer waits. Excludes
    /// scene loading, input decoding and renderer construction.
    pub setup_time: Duration,
    pub chart_bytes: usize,
    pub submissions: u64,
    pub gpu_samples: u64,
    pub gpu_time: Duration,
    pub max_gpu_time: Duration,
}

pub(super) struct Pages {
    stream: VirtualTextures,
    id: TextureId,
    layout: PageLayout,
    _chart: ManagedImage,
    hybrid: bool,
    view: Option<View>,
    requested: Option<View>,
    cooldown: bool,
    stats: GroundPageStats,
    #[cfg(feature = "frame-profiling")]
    issued: Option<trace::FrameCounters>,
}

impl Pages {
    pub fn material(&self) -> Result<MaterialTexture> {
        self.stream.material_planes(self.id, ground::PLANES)
    }
    pub fn stats(&self) -> GroundPageStats {
        GroundPageStats {
            stream: self.stream.stats(),
            ..self.stats
        }
    }

    fn request(&mut self, view: View) -> Result<bool> {
        let predicted = view.ahead(self.view);
        self.view = Some(view);
        if self.requested == Some(predicted) {
            return Ok(false);
        }
        self.stream.begin_requests();
        predicted.visit(self.layout, |page, weight| {
            self.stream.prefetch(self.id, page, weight)
        })?;
        self.requested = Some(predicted);
        Ok(true)
    }

    fn collect(&mut self, queue: &mut TransferQueue<'_>, timeout: Duration) -> Result<bool> {
        let Some(id) = self.stream.pending_frame() else {
            return Ok(true);
        };
        let Some(done) = queue.wait(id, timeout)? else {
            if timeout.is_zero() {
                return Ok(false);
            }
            return Err("ground page submission timed out".into());
        };
        self.stream.observe(&done);
        self.stats.submissions += 1;
        #[cfg(feature = "frame-profiling")]
        let issued = self.issued.take();
        if let Some(sashiko_renderer::core::GpuTiming::Available { elapsed, .. }) =
            done.metrics().map(|m| m.gpu)
        {
            #[cfg(feature = "frame-profiling")]
            if let Some(row) = issued {
                row.count("ground_vt.gpu_ns", elapsed.as_nanos() as u64);
            }
            self.stats.gpu_time += elapsed;
            self.stats.max_gpu_time = self.stats.max_gpu_time.max(elapsed);
            self.stats.gpu_samples += 1;
        }
        Ok(true)
    }

    pub fn advance(
        &mut self,
        renderer: &mut WindowRenderer,
        detail: &TerrainDetail,
        lens: Lens,
        extent: [u32; 2],
    ) -> Result<()> {
        #[cfg(feature = "frame-profiling")]
        let _timer = trace::zone("ground_vt");
        let view = View::new(detail, lens, extent, self.hybrid);
        // Pace moving views at one batch per two draws. Retain the last
        // pose so lookahead is in frame units even when we skip a batch.
        if std::mem::take(&mut self.cooldown) && self.view != Some(view) {
            self.view = Some(view);
            return Ok(());
        }
        let moved = self.request(view)?;
        if !moved && !self.stream.has_work() {
            return Ok(());
        }
        let mut queue = renderer.transfer_queue()?;
        if self.collect(&mut queue, Duration::ZERO)? {
            #[cfg(feature = "frame-profiling")]
            let before = self.stream.stats();
            self.stream.dispatch()?;
            self.stream.update_on(&mut queue)?;
            self.cooldown = self.stream.pending_frame().is_some();
            #[cfg(feature = "frame-profiling")]
            if let Some(row) = trace::FrameCounters::current() {
                let after = self.stream.stats();
                row.count("ground_vt.generated", after.generated - before.generated);
                row.count("ground_vt.published", after.published - before.published);
                row.count("ground_vt.evicted", after.evicted - before.evicted);
                row.count("ground_vt.deferred", after.deferred - before.deferred);
                row.count(
                    "ground_vt.transfer_bytes",
                    after.transfer_bytes - before.transfer_bytes,
                );
                if self.stream.pending_frame().is_some() {
                    row.count("ground_vt.submissions", 1);
                    self.issued = Some(row);
                }
            }
        }
        Ok(())
    }

    pub fn drain(&mut self, renderer: &mut WindowRenderer) -> Result<()> {
        self.collect(&mut renderer.transfer_queue()?, WAIT)?;
        Ok(())
    }
}
