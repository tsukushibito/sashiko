use crate::studio::{Desk, LIVE, UI_DRAWS};
use sashiko_renderer_pbr::{
    AssetCapacity, AssetPrepareError, CapacityRecovery, Frame, GraphCapacityKind,
    PipelineResult as Result, WindowRenderer,
    core::{
        capacity::RuntimeCapacityKind,
        graph::ImageDesc,
        runtime::{FrameId, ManagedImage},
    },
    pipeline::AssetPreparation,
};
use sashiko_ui::{ImageId, Rect};
use sashiko_ui_renderer::{
    ResolvedImage,
    atlas::GlyphAtlas,
    surface::{Surface, SurfaceRenderer},
};
use std::{
    task::Poll,
    time::{Duration, Instant},
};

const PAGE: u32 = 1536;
const SLOTS: usize = 7;

pub struct Textures {
    renderer: SurfaceRenderer,
    atlas: Option<GlyphAtlas>,
    slots: [Option<(u64, ManagedImage)>; SLOTS],
    case: String,
    changed: bool,
    transfer: Transfer,
}
impl Default for Textures {
    fn default() -> Self {
        Self {
            renderer: SurfaceRenderer::new(UI_DRAWS),
            atlas: None,
            slots: std::array::from_fn(|_| None),
            case: String::new(),
            changed: false,
            transfer: Transfer::default(),
        }
    }
}

/// A changed UI can share both Graph slots with terrain and presentation.
/// Retry only rejected work. Once accepted, the slot holds the image and
/// the ticket is consumed exactly once before drawing or resizing.
#[derive(Default)]
struct Transfer {
    ticket: Option<FrameId>,
    started: Option<Instant>,
}

fn transient(error: &AssetPrepareError) -> bool {
    let Some(capacity) = error.capacity() else {
        return false;
    };
    let slot = match capacity {
        AssetCapacity::Graph(detail) => detail.kind == GraphCapacityKind::Slots,
        AssetCapacity::Runtime(detail) => matches!(
            detail.resource,
            RuntimeCapacityKind::ExecutionSlots | RuntimeCapacityKind::ResultSlots
        ),
    };
    slot && matches!(
        capacity.recovery(),
        CapacityRecovery::Poll | CapacityRecovery::ReleaseOwners | CapacityRecovery::ReleaseResults
    )
}

impl Transfer {
    fn poll(&mut self, window: &mut WindowRenderer) -> Result<Poll<()>> {
        if let Some(ticket) = self.ticket
            && window.poll_texture_upload(ticket)?
        {
            self.ticket = None;
            self.started = None;
        }
        if self
            .started
            .is_some_and(|t| t.elapsed() > Duration::from_secs(60))
        {
            return Err("studio texture upload timed out".into());
        }
        Ok(if self.ticket.is_some() {
            Poll::Pending
        } else {
            Poll::Ready(())
        })
    }

    fn submit(
        &mut self,
        window: &mut WindowRenderer,
        desc: ImageDesc,
        bytes: &[u8],
        slot: &mut Option<(u64, ManagedImage)>,
        stamp: u64,
    ) -> Result<Poll<()>> {
        self.started.get_or_insert_with(Instant::now);
        match window.upload_texture_mips("studio", desc, 0..1, bytes) {
            Ok((ticket, image)) => {
                self.ticket = Some(ticket);
                *slot = Some((stamp, image));
            }
            Err(e) if transient(&e) => {}
            Err(e) => return Err(e.into()),
        }
        Ok(Poll::Pending)
    }
}

impl Textures {
    pub fn reserve(descs: &mut Vec<ImageDesc>, [w, h]: [u32; 2]) {
        // One current and two retiring generations for two presentation slots.
        descs.extend([ImageDesc::rgba8(PAGE, PAGE); 3]);
        descs.extend([ImageDesc::rgba8(240, 1350); 3]);
        descs.extend([ImageDesc::rgba8(w, h); 15]);
    }
    /// Prepare one immutable UI update. Presentation retries keep the same Desk.
    pub fn prepare(&mut self, desk: &Desk) -> Result<()> {
        let ui = desk.ui();
        if self.atlas.as_ref().is_none_or(|a| !a.covers(ui.list())) {
            let atlas = GlyphAtlas::prepare_visible(PAGE, PAGE, ui.layouts(), ui.list())
                .map_err(|_| "review glyph atlas is full")?;
            self.slots[0] = None;
            self.atlas = Some(atlas);
        }
        if self.case != desk.review().data.id {
            self.case.clone_from(&desk.review().data.id);
            self.slots[1..].fill_with(|| None);
        }
        self.changed = true;
        Ok(())
    }
    /// Only at an explicit resize or shutdown, return the last accepted ticket.
    pub fn drain(&mut self, window: &mut WindowRenderer) -> Result<()> {
        while self.transfer.ticket.is_some() && self.transfer.poll(window)?.is_pending() {
            std::thread::yield_now();
        }
        // A minimized window stops drawing. Do not charge that time to a
        // request that was rejected before it obtained a ticket.
        self.transfer.started = None;
        Ok(())
    }
    pub fn poll(&mut self, window: &mut WindowRenderer, desk: &Desk) -> Result<Poll<()>> {
        if !self.changed {
            return Ok(Poll::Ready(()));
        }
        if self.transfer.poll(window)?.is_pending() {
            return Ok(Poll::Pending);
        }
        if self.slots[0].is_none() {
            let atlas = self.atlas.as_ref().ok_or("unprepared studio glyphs")?;
            return self.transfer.submit(
                window,
                atlas.desc(),
                atlas.pixels(),
                &mut self.slots[0],
                0,
            );
        }
        let mut used = [false; SLOTS];
        for (id, stamp, image) in desk.photos() {
            let i = id as usize;
            used[i] = true;
            if self.slots[i].as_ref().is_none_or(|(v, _)| *v != stamp) {
                let [w, h] = image.size;
                return self.transfer.submit(
                    window,
                    ImageDesc::rgba8(w, h),
                    &image.rgba,
                    &mut self.slots[i],
                    stamp,
                );
            }
        }
        for (i, slot) in self.slots.iter_mut().enumerate().skip(1) {
            if !used[i] {
                *slot = None;
            }
        }
        self.changed = false;
        Ok(Poll::Ready(()))
    }
    pub fn draw(&mut self, frame: &mut Frame<'_>, desk: &Desk) -> Result<()> {
        let atlas = self.atlas.as_ref().ok_or("unprepared studio glyphs")?;
        frame.compose_surface(|g, target, extent, scene, program| {
            let mut views = [None; SLOTS];
            for (slot, view) in self.slots.iter().zip(&mut views) {
                if let Some((_, image)) = slot {
                    let resource = g.import_image("studio", image.snapshot())?;
                    *view = Some(g.image_view(resource, 0, 0)?);
                }
            }
            let page = views[0].ok_or("missing glyph page")?;
            let ui = desk.ui();
            let surface = Surface {
                target,
                extent,
                logical_size: ui.size,
                program,
                atlas: page,
            };
            self.renderer.record(g, surface, ui.list(), |id| match id {
                ImageId::Glyph(id) => atlas.resolve(page, id),
                ImageId::Asset(id) => {
                    let view = if id == LIVE {
                        scene?
                    } else {
                        (*views.get(id as usize)?)?
                    };
                    Some(ResolvedImage {
                        view,
                        uv: Rect::UNIT,
                    })
                }
            })?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_renderer_pbr::core::{graph::GraphError, runtime::TextureUploadError};

    #[test]
    fn studio_retries_busy_graph_slots_but_not_a_missing_reservation_or_bad_image() {
        let upload = |e| AssetPrepareError::from(TextureUploadError::Graph(e));
        let slots = |n| {
            upload(GraphError::capacity_error(
                GraphCapacityKind::Slots,
                n,
                Some(n + 1),
            ))
        };
        assert!(transient(&slots(2)));
        assert!(!transient(&slots(0)));
        assert!(!transient(&upload(GraphError::invalid_input(
            "truncated texture"
        ))));
    }
}
