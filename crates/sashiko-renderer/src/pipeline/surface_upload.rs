//! Whole-chart streaming for ordinary, non-virtual surface textures.
use super::{
    PipelineResult, ResidentBakedLighting,
    scene::{ResidentSurfacePage, SurfaceImage},
};
use crate::pbr::{LightmapAddress, LightmapPage};
use sashiko_renderer_core::{
    graph::{GraphPool, ImageDesc},
    runtime::{FrameCompletion, FrameId, ManagedImage, Runtime, TextureUpload},
};

/// Keeps the validated page immutable until every chunk has been submitted.
/// The previous chart remains drawable until the last upload completes.
pub struct SurfaceUpload {
    data: std::sync::Arc<LightmapPage>,
    upload: TextureUpload,
    ready: Option<(FrameId, ManagedImage)>,
}

impl SurfaceUpload {
    /// Each streamed texture is a single UV chart with its own registration.
    /// Prepare both the old and the new image class before promotion.
    pub fn new(data: std::sync::Arc<LightmapPage>) -> PipelineResult<Self> {
        if f32::from_le_bytes(data.rgba32f()[..4].try_into().unwrap()) != 1.0 {
            return Err("whole-chart streaming requires a single placement".into());
        }
        Ok(Self {
            upload: TextureUpload::new(data.image_desc()),
            data,
            ready: None,
        })
    }
    pub fn desc(&self) -> ImageDesc {
        self.data.image_desc()
    }
    pub fn submitted_bytes(&self) -> usize {
        self.upload.submitted_bytes()
    }
    pub fn submit_next(
        &mut self,
        rt: &mut Runtime,
        pool: &mut GraphPool,
        budget: u64,
    ) -> PipelineResult<FrameId> {
        let (id, image) =
            self.upload
                .submit_next(rt, pool, "surface mip", self.data.rgba32f(), budget)?;
        self.ready = image.map(|image| (id, image));
        Ok(id)
    }

    /// The first insertion reserves a placement at setup. Subsequent calls
    /// replace only a streamed page, preserving its slot and any in-flight views.
    pub fn publish(
        &mut self,
        completed: &FrameCompletion,
        selection: &mut ResidentBakedLighting,
        placement: u32,
    ) -> PipelineResult<bool> {
        if self
            .ready
            .as_ref()
            .is_none_or(|(id, _)| *id != completed.id())
        {
            return Ok(false);
        }
        if let Some(address) = selection.placements.get(&placement) {
            let SurfaceImage::Mip(image) = &mut selection.pages[address.page].irradiance else {
                return Err("placement already uses a different surface source".into());
            };
            *image = self.ready.take().unwrap().1;
        } else {
            let page = selection.pages.len();
            selection
                .placements
                .insert(placement, LightmapAddress { page, slot: 1 });
            selection.pages.push(ResidentSurfacePage {
                irradiance: SurfaceImage::Mip(self.ready.take().unwrap().1),
                auxiliary: None,
            });
        }
        Ok(true)
    }
}
