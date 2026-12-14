//! Shape and rasterize at preparation boundaries. A layout owns references to the
//! exact masks used by its positioned glyphs, independently of any GPU atlas.

use crate::{Draw, ImageId, Paint, Rect};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{collections::HashMap, sync::Arc};
mod distance;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rasterization {
    #[default]
    Coverage,
    SignedDistance,
}

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, fontdb,
};

pub struct TextEngine {
    mode: Rasterization,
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
    scale: f32,
    distance: bool,
}

pub struct TextLayout {
    hits: Vec<([f32; 2], usize)>,
    caret: Option<Rect>,
    selection: Vec<Rect>,
    size: [f32; 2],
    glyphs: Vec<PositionedGlyph>,
}

impl TextLayout {
    /// Pick the closest caret on the closest visual line. Editor layouts only.
    pub fn hit(&self, [x, y]: [f32; 2]) -> Option<usize> {
        self.hits
            .iter()
            .min_by(|a, b| {
                (a.0[1] - y)
                    .abs()
                    .total_cmp(&(b.0[1] - y).abs())
                    .then_with(|| (a.0[0] - x).abs().total_cmp(&(b.0[0] - x).abs()))
            })
            .map(|h| h.1)
    }
    pub fn caret(&self) -> Option<Rect> {
        self.caret
    }
    pub fn selection(&self) -> &[Rect] {
        &self.selection
    }
    /// Visit paint commands without rebuilding the shaped run.
    pub fn draws(&self, origin: [f32; 2], clip: Option<Rect>) -> impl Iterator<Item = Draw> + '_ {
        self.colored(origin, clip, [1.; 4])
    }
    pub fn colored(
        &self,
        origin: [f32; 2],
        clip: Option<Rect>,
        color: [f32; 4],
    ) -> impl Iterator<Item = Draw> + '_ {
        self.glyphs.iter().map(move |glyph| {
            let min = [origin[0] + glyph.origin[0], origin[1] + glyph.origin[1]];
            let size = glyph.mask.size().map(|v| v as f32 * glyph.scale);
            Draw {
                bounds: Rect {
                    min,
                    max: [min[0] + size[0], min[1] + size[1]],
                },
                clip,
                paint: if glyph.distance {
                    Paint::Distance {
                        glyph: glyph.mask.id(),
                        color,
                        range: distance::RANGE * glyph.scale,
                    }
                } else if color == [1.; 4] {
                    Paint::Image(ImageId::Glyph(glyph.mask.id()))
                } else {
                    Paint::Texture {
                        image: ImageId::Glyph(glyph.mask.id()),
                        uv: Rect::UNIT,
                        srgb: false,
                        radius: 0.,
                        tint: color,
                    }
                },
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
            mode: Rasterization::Coverage,
            fonts: FontSystem::new_with_locale_and_db(locale.to_owned(), db),
            raster: SwashCache::new(),
            masks: HashMap::new(),
        })
    }

    /// Existing layouts retain their mask and shader choice.
    pub fn set_rasterization(&mut self, mode: Rasterization) {
        if self.mode != mode {
            self.mode = mode;
            self.masks.clear();
        }
    }
    pub fn retain_in_use(&mut self) {
        self.masks.retain(|_, m| Arc::strong_count(m) > 1);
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
            hits: Vec::new(),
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
        let mut offset = 0;
        let mut line = 0;
        for run in buffer.layout_runs() {
            if let Some([a, b]) = cursors {
                while line < run.line_i {
                    offset += text[offset..].find('\n').unwrap() + 1;
                    line += 1;
                }
                let y = run.line_top + run.line_height * 0.5;
                if run.glyphs.is_empty() {
                    layout.hits.push(([0., y], offset));
                }
                for glyph in run.glyphs {
                    let (x1, x2) = if glyph.level.is_rtl() {
                        (glyph.x + glyph.w, glyph.x)
                    } else {
                        (glyph.x, glyph.x + glyph.w)
                    };
                    layout.hits.push(([x1, y], offset + glyph.start));
                    layout.hits.push(([x2, y], offset + glyph.end));
                }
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
                if glyph.glyph_id == 0 && self.mode == Rasterization::Coverage {
                    return Err(TextError::MissingGlyph);
                }
                let distance = self.mode == Rasterization::SignedDistance;
                let (key, x, y, scale) = if distance {
                    let key = CacheKey::new(
                        glyph.font_id,
                        glyph.glyph_id,
                        distance::EM,
                        (0., 0.),
                        glyph.font_weight,
                        glyph.cache_key_flags | cosmic_text::CacheKeyFlags::DISABLE_HINTING,
                    )
                    .0;
                    (
                        key,
                        glyph.x + glyph.font_size * glyph.x_offset,
                        run.line_y + glyph.y - glyph.font_size * glyph.y_offset,
                        glyph.font_size / distance::EM,
                    )
                } else {
                    let p = glyph.physical((0., run.line_y), 1.);
                    (p.cache_key, p.x as f32, p.y as f32, 1.)
                };
                let mask = match self.masks.entry(key) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let image = self
                            .raster
                            .get_image_uncached(&mut self.fonts, key)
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
                        let size = [image.placement.width, image.placement.height];
                        let (size, coverage, pad) = if distance && !image.data.is_empty() {
                            let (size, field) = distance::field(size, &image.data);
                            (size, field, distance::PAD as i32)
                        } else {
                            (size, image.data, 0)
                        };
                        entry.insert(Arc::new(GlyphMask {
                            id: GlyphId(id),
                            size,
                            coverage,
                            bearing: [image.placement.left - pad, image.placement.top + pad],
                        }))
                    }
                };
                if !mask.coverage.is_empty() {
                    layout.glyphs.push(PositionedGlyph {
                        origin: [
                            x + mask.bearing[0] as f32 * scale,
                            y - mask.bearing[1] as f32 * scale,
                        ],
                        mask: Arc::clone(mask),
                        scale,
                        distance,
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
    fn sdf_is_shared_at_different_sizes_and_keeps_editor_coordinates() {
        let font =
            include_bytes!("../../../examples/renderer-scenes/assets/gui/NotoSansJP-Regular.otf");
        let mut engine = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
        engine.set_rasterization(Rasterization::SignedDistance);
        let small = engine
            .prepare_editor("谷\n山", "Noto Sans JP", [14., 20.], 100., 0, 3)
            .unwrap();
        let large = engine
            .prepare("谷", "Noto Sans JP", 42., 60., None)
            .unwrap();
        assert!(Arc::ptr_eq(&small.glyphs[0].mask, &large.glyphs[0].mask));
        assert_eq!(small.hit([0., 27.]), Some(4));
        let a = small.draws([0.; 2], None).next().unwrap();
        let b = large.draws([0.; 2], None).next().unwrap();
        assert!(matches!(a.paint, Paint::Distance { .. }));
        assert!((a.bounds.size()[0] * 3. - b.bounds.size()[0]).abs() < 0.01);
        engine.set_rasterization(Rasterization::Coverage);
        assert!(matches!(
            small.draws([0.; 2], None).next().unwrap().paint,
            Paint::Distance { .. }
        ));
    }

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
