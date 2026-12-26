//! A GPU source supplies a CPU root at load and records detail tiles directly
//! into the stream's graph. One generated image contains all material planes.
use super::*;
use sashiko_asset::vt::{PageLayout, PageProducer};
use sashiko_renderer_pbr::core::graph::{Graph, ImageHandle};

pub(super) const GENERATED: &str = "VT generated tile";
pub(super) const COPY: &str = "VT generated copy";

/// Cover the entire output, including the gutter of each plane. Handles are
/// local to this graph and do not provide write access to live atlas images.
#[derive(Clone, Copy)]
pub struct GpuPage {
    pub key: PageKey,
    pub layout: PageLayout,
    pub revision: u64,
    pub output: ImageHandle,
}

/// PageProducer initializes only the mandatory root at revision zero.
/// Other pages use record, which can be called again after backpressure.
/// Reserve all inputs, parameters and dispatches for one page in prepare.
/// The stream reserves the output image, copy, directory updates and fences.
/// Keep revision inputs valid through their last GPU consumer.
pub trait GpuPageProducer: PageProducer + Send + Sync {
    fn prepare(&self, prep: &mut Preparation) -> PipelineResult<()>;
    fn record(&self, graph: &mut Graph, page: GpuPage) -> PipelineResult<()>;
}

pub(super) struct Generation {
    pub producer: Arc<dyn GpuPageProducer>,
    pub revision: u64,
    pub limit: usize,
    pub output: ImageDesc,
}

impl VirtualPlan {
    /// Register a linear RGBA8 tile stack. Limit compute jobs per update
    /// independently of queue length. Device copies count toward the same
    /// transfer budget as CPU uploads.
    pub fn register_gpu(
        &mut self,
        producer: Arc<dyn GpuPageProducer>,
        slots: u16,
        pages_per_update: usize,
    ) -> io::Result<TextureId> {
        let layout = producer.layout();
        if layout.format() != PageFormat::Image(crate::ImageBlobFormat::Rgba8)
            || !(1..=self.jobs).contains(&pages_per_update)
        {
            return Err(invalid("invalid generated VT format or generation limit"));
        }
        let [w, h] = layout.extent();
        let id = self.register(producer.clone(), slots)?;
        self.entries[id.index].generation = Some(Generation {
            producer,
            revision: 0,
            limit: pages_per_update.min(slots as usize),
            output: ImageDesc::rgba8(w, h),
        });
        Ok(id)
    }
}

impl VirtualTextures {
    /// Advance a generated source at an edit boundary. Include every affected
    /// mip and border in the predicate. An obsolete queued or submitted result
    /// cannot publish after the corresponding revision change.
    pub fn revise_gpu(
        &mut self,
        id: TextureId,
        dirty: impl FnMut(PageKey) -> bool,
    ) -> io::Result<u64> {
        let index = self.index(id)?;
        let image = &mut self.images[index];
        let generation = image
            .generation
            .as_mut()
            .ok_or_else(|| invalid("expected a GPU page producer"))?;
        let revision = generation
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("VT revision exhausted"))?;
        self.pools[image.pool].table.invalidate_where(dirty)?;
        generation.revision = revision;
        Ok(revision)
    }
}
