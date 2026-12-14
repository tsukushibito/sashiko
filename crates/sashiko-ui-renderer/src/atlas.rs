//! An immutable placement generation for prepared monochrome glyphs. Compile a
//! replacement at a resource-change boundary. A graph upload snapshots its bytes.
use crate::ResolvedImage;
use sashiko_renderer::core::graph::{Graph, GraphError, ImageDesc, ImageView};
use sashiko_ui::{
    Rect,
    text::{GlyphId, TextLayout},
};
use std::collections::HashMap;

pub struct GlyphAtlas {
    desc: ImageDesc,
    rgba: Vec<u8>,
    slots: HashMap<GlyphId, Rect>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct AtlasFull;

impl GlyphAtlas {
    pub fn prepare<'a>(
        width: u32,
        height: u32,
        layouts: impl IntoIterator<Item = &'a TextLayout>,
    ) -> Result<Self, AtlasFull> {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or(AtlasFull)?;
        if len == 0 {
            return Err(AtlasFull);
        }
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(len).map_err(|_| AtlasFull)?;
        rgba.resize(len, 0);
        let mut slots = HashMap::new();
        let (mut x, mut y, mut row_height) = (0u32, 0u32, 0u32);
        for layout in layouts {
            for glyph in layout.glyphs() {
                let mask = &glyph.mask;
                if slots.contains_key(&mask.id()) {
                    continue;
                }
                let [w, h] = mask.size();
                if w > width {
                    return Err(AtlasFull);
                }
                if w > width - x {
                    x = 0;
                    y += row_height;
                    row_height = 0;
                }
                if h > height - y {
                    return Err(AtlasFull);
                }
                for (row, source) in mask.coverage().chunks_exact(w as usize).enumerate() {
                    let offset = ((y as usize + row) * width as usize + x as usize) * 4;
                    for (pixel, &coverage) in rgba[offset..offset + 4 * w as usize]
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(source)
                    {
                        *pixel = [coverage; 4];
                    }
                }
                slots.insert(
                    mask.id(),
                    Rect {
                        min: [x as f32 / width as f32, y as f32 / height as f32],
                        max: [
                            (x + w) as f32 / width as f32,
                            (y + h) as f32 / height as f32,
                        ],
                    },
                );
                x += w;
                row_height = row_height.max(h);
            }
        }
        Ok(Self {
            desc: ImageDesc::rgba8(width, height),
            rgba,
            slots,
        })
    }

    pub fn desc(&self) -> ImageDesc {
        self.desc
    }
    pub fn contains(&self, id: GlyphId) -> bool {
        self.slots.contains_key(&id)
    }
    pub fn pixels(&self) -> &[u8] {
        &self.rgba
    }

    pub fn upload(&self, graph: &mut Graph) -> Result<ImageView, GraphError> {
        let image = graph.image("GUI glyph atlas", self.desc)?;
        graph.upload_image("GUI glyph coverage", image, &self.rgba)?;
        graph.image_view(image, 0, 0)
    }

    pub fn resolve(&self, view: ImageView, id: GlyphId) -> Option<ResolvedImage> {
        self.slots.get(&id).map(|&uv| ResolvedImage { view, uv })
    }
}
