use crate::studio::{Desk, LIVE, UI_DRAWS};
use sashiko_renderer::{
    Frame, WindowRenderer,
    core::{graph::ImageDesc, runtime::ManagedImage},
    pipeline::{AssetPreparation, PipelineResult as Result},
};
use sashiko_ui::{ImageId, Rect};
use sashiko_ui_renderer::{
    ResolvedImage,
    atlas::GlyphAtlas,
    surface::{Surface, SurfaceRenderer},
};
use std::time::{Duration, Instant};

const PAGE: u32 = 1536;
const SLOTS: usize = 7;

pub struct Textures {
    renderer: SurfaceRenderer,
    atlas: Option<GlyphAtlas>,
    slots: [Option<(u64, ManagedImage)>; SLOTS],
    case: String,
}
impl Default for Textures {
    fn default() -> Self {
        Self {
            renderer: SurfaceRenderer::new(UI_DRAWS),
            atlas: None,
            slots: std::array::from_fn(|_| None),
            case: String::new(),
        }
    }
}

fn upload(window: &mut WindowRenderer, desc: ImageDesc, bytes: &[u8]) -> Result<ManagedImage> {
    // Explicit presentation/document change only. The upload ticket protects
    // staging and the returned registration protects already submitted draws.
    let (ticket, image) = window.upload_texture_mips("studio", desc, 0..1, bytes)?;
    let then = Instant::now();
    while !window.poll_texture_upload(ticket)? {
        if then.elapsed() > Duration::from_secs(60) {
            return Err("studio texture upload timed out".into());
        }
        std::thread::yield_now();
    }
    Ok(image)
}

impl Textures {
    pub fn reserve(descs: &mut Vec<ImageDesc>, [w, h]: [u32; 2]) {
        // One current and two retiring generations for two presentation slots.
        descs.extend([ImageDesc::rgba8(PAGE, PAGE); 3]);
        descs.extend([ImageDesc::rgba8(240, 1350); 3]);
        descs.extend([ImageDesc::rgba8(w, h); 15]);
    }
    pub fn sync(&mut self, window: &mut WindowRenderer, desk: &Desk) -> Result<()> {
        let ui = desk.ui();
        if self.atlas.as_ref().is_none_or(|a| {
            ui.layouts()
                .any(|l| l.glyphs().iter().any(|g| !a.contains(g.mask.id())))
        }) {
            let atlas = GlyphAtlas::prepare(PAGE, PAGE, ui.layouts())
                .map_err(|_| "review glyph atlas is full")?;
            let owner = upload(window, atlas.desc(), atlas.pixels())?;
            self.slots[0] = Some((0, owner));
            self.atlas = Some(atlas);
        }
        if self.case != desk.review().data.id {
            self.case.clone_from(&desk.review().data.id);
            self.slots[1..].fill_with(|| None);
        }
        let mut used = [false; SLOTS];
        for (id, stamp, image) in desk.photos() {
            let i = id as usize;
            used[i] = true;
            if self.slots[i].as_ref().is_none_or(|(v, _)| *v != stamp) {
                let [w, h] = image.size;
                self.slots[i] = Some((stamp, upload(window, ImageDesc::rgba8(w, h), &image.rgba)?));
            }
        }
        for (i, slot) in self.slots.iter_mut().enumerate().skip(1) {
            if !used[i] {
                *slot = None;
            }
        }
        Ok(())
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
