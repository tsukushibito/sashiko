//! Shape and rasterize at preparation boundaries. A layout owns references to the
//! exact masks used by its positioned glyphs, independently of any GPU atlas.

use crate::{Draw, ImageId, Paint, Rect};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{collections::HashMap, sync::Arc};

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, fontdb,
};

pub struct TextEngine {
    fonts: FontSystem,
    raster: SwashCache,
    masks: HashMap<CacheKey, Arc<GlyphMask>>,
}

#[derive(Debug)]
pub enum TextError {
    InvalidCursor,
    NoFontFaces,
    InvalidMetrics,
    MissingGlyph,
    UnsupportedRasterFormat,
}

#[derive(Debug)]
pub struct GlyphMask {
    id: GlyphId,
    size: [u32; 2],
    bearing: [i32; 2],
    coverage: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct GlyphId(u64);

impl GlyphMask {
    pub fn id(&self) -> GlyphId {
        self.id
    }
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn coverage(&self) -> &[u8] {
        &self.coverage
    }
}

pub struct PositionedGlyph {
    pub origin: [f32; 2],
    pub mask: Arc<GlyphMask>,
}

pub struct TextLayout {
    caret: Option<Rect>,
    selection: Vec<Rect>,
    size: [f32; 2],
    glyphs: Vec<PositionedGlyph>,
}

impl TextLayout {
    pub fn caret(&self) -> Option<Rect> {
        self.caret
    }
    pub fn selection(&self) -> &[Rect] {
        &self.selection
    }
    /// Visit paint commands without rebuilding the shaped run.
    pub fn draws(&self, origin: [f32; 2], clip: Option<Rect>) -> impl Iterator<Item = Draw> + '_ {
        self.glyphs.iter().map(move |glyph| {
            let min = [origin[0] + glyph.origin[0], origin[1] + glyph.origin[1]];
            let size = glyph.mask.size();
            Draw {
                bounds: Rect {
                    min,
                    max: [min[0] + size[0] as f32, min[1] + size[1] as f32],
                },
                clip,
                paint: Paint::Image(ImageId::Glyph(glyph.mask.id())),
            }
        })
    }
    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    pub fn glyphs(&self) -> &[PositionedGlyph] {
        &self.glyphs
    }
}

impl TextEngine {
    /// Use only the supplied font resources, including fallback faces.
    pub fn new(locale: &str, faces: impl IntoIterator<Item = Vec<u8>>) -> Result<Self, TextError> {
        let mut db = fontdb::Database::new();
        for face in faces {
            db.load_font_data(face);
        }
        if db.faces().next().is_none() {
            return Err(TextError::NoFontFaces);
        }
        Ok(Self {
            fonts: FontSystem::new_with_locale_and_db(locale.to_owned(), db),
            raster: SwashCache::new(),
            masks: HashMap::new(),
        })
    }

    /// Prepare one label. Retain this result for layout, paint and repeated frames.
    pub fn prepare(
        &mut self,
        text: &str,
        family: &str,
        font_size: f32,
        line_height: f32,
        wrap_width: Option<f32>,
    ) -> Result<TextLayout, TextError> {
        self.shape(text, family, font_size, line_height, wrap_width, None)
    }

    /// Byte offsets refer to the LF-separated display text after IME composition.
    pub fn prepare_editor(
        &mut self,
        text: &str,
        family: &str,
        metrics: [f32; 2],
        width: f32,
        anchor: usize,
        caret: usize,
    ) -> Result<TextLayout, TextError> {
        if !text.is_char_boundary(anchor) || !text.is_char_boundary(caret) {
            return Err(TextError::InvalidCursor);
        }
        self.shape(
            text,
            family,
            metrics[0],
            metrics[1],
            Some(width),
            Some([anchor, caret]),
        )
    }

    fn shape(
        &mut self,
        text: &str,
        family: &str,
        font_size: f32,
        line_height: f32,
        wrap_width: Option<f32>,
        selection: Option<[usize; 2]>,
    ) -> Result<TextLayout, TextError> {
        if [font_size, line_height]
            .into_iter()
            .chain(wrap_width)
            .any(|v| !v.is_finite() || v <= 0.0)
        {
            return Err(TextError::InvalidMetrics);
        }
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(font_size, line_height));
        buffer.set_size(wrap_width, None);
        buffer.set_text(
            text,
            &Attrs::new().family(Family::Name(family)),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut layout = TextLayout {
            caret: None,
            selection: Vec::new(),
            size: [0.0; 2],
            glyphs: Vec::new(),
        };
        let cursors = selection.map(|offsets| {
            offsets.map(|offset| {
                let before = &text[..offset];
                let line = before.bytes().filter(|&b| b == b'\n').count();
                let index = before.rsplit('\n').next().unwrap_or_default().len();
                cosmic_text::Cursor::new(line, index)
            })
        });
        if let Some([_, caret]) = cursors
            && let Some((x, y)) = buffer.cursor_position(&caret)
        {
            layout.caret = Some(Rect {
                min: [x, y],
                max: [x + 1., y + line_height],
            });
        }
        for run in buffer.layout_runs() {
            if let Some([a, b]) = cursors {
                let (start, end) = (a.min(b), a.max(b));
                if start != end && (start.line..=end.line).contains(&run.line_i) {
                    layout
                        .selection
                        .extend(run.highlight(start, end).map(|(x, w)| Rect {
                            min: [x, run.line_top],
                            max: [x + w, run.line_top + run.line_height],
                        }));
                }
            }
            layout.size[0] = layout.size[0].max(run.line_w);
            layout.size[1] = layout.size[1].max(run.line_top + run.line_height);
            for glyph in run.glyphs {
                if glyph.glyph_id == 0 {
                    return Err(TextError::MissingGlyph);
                }
                let physical = glyph.physical((0.0, run.line_y), 1.0);
                let mask = match self.masks.entry(physical.cache_key) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let image = self
                            .raster
                            .get_image_uncached(&mut self.fonts, physical.cache_key)
                            .ok_or(TextError::MissingGlyph)?;
                        if image.content != SwashContent::Mask {
                            return Err(TextError::UnsupportedRasterFormat);
                        }
                        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
                        let id = NEXT_ID
                            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
                                id.checked_add(1)
                            })
                            .expect("exhausted all glyph identities");
                        entry.insert(Arc::new(GlyphMask {
                            id: GlyphId(id),
                            size: [image.placement.width, image.placement.height],
                            bearing: [image.placement.left, image.placement.top],
                            coverage: image.data,
                        }))
                    }
                };
                if !mask.coverage.is_empty() {
                    layout.glyphs.push(PositionedGlyph {
                        origin: [
                            physical.x as f32 + mask.bearing[0] as f32,
                            physical.y as f32 - mask.bearing[1] as f32,
                        ],
                        mask: Arc::clone(mask),
                    });
                }
            }
        }
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_runs_share_raster_data_between_layouts() {
        let font =
            include_bytes!("../../../examples/renderer-scenes/assets/gui/NotoSansJP-Regular.otf");
        let mut engine = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
        let label = engine
            .prepare("回復", "Noto Sans JP", 24.0, 32.0, None)
            .unwrap();
        let wrapped = engine
            .prepare("回復", "Noto Sans JP", 24.0, 32.0, Some(25.0))
            .unwrap();
        assert_eq!(label.glyphs.len(), 2);
        assert!(label.size[0] > wrapped.size[0]);
        assert!(label.size[1] < wrapped.size[1]);
        assert!(Arc::ptr_eq(&label.glyphs[0].mask, &wrapped.glyphs[0].mask));
        assert!(
            label.glyphs[0]
                .mask
                .coverage
                .iter()
                .any(|&a| a > 0 && a < 255)
        );
        assert!(wrapped.glyphs[1].origin[1] > wrapped.glyphs[0].origin[1]);
    }
}
