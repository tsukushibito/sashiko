//! Multi-panel layouts, image view transforms and item selection for tools.
use crate::Rect;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panels {
    pub left: f32,
    pub right: f32,
    pub collapsed: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Columns {
    pub left: Option<Rect>,
    pub center: Rect,
    pub right: Rect,
    pub left_handle: Option<Rect>,
    pub right_handle: Rect,
}
impl Default for Panels {
    fn default() -> Self {
        Self {
            left: 198.,
            right: 346.,
            collapsed: false,
        }
    }
}
impl Panels {
    /// Keep the inspector usable on small windows. Auto-hiding the navigator
    /// while narrow must not overwrite the user's stored preference.
    pub fn layout(self, area: Rect) -> Columns {
        let [w, h] = area.size();
        let [x, y] = area.min;
        let inspector_min = 300f32.min(w * 0.48);
        let reserve = if !self.collapsed && w >= 900. {
            568.
        } else {
            422.
        };
        let right = self
            .right
            .clamp(inspector_min, 540f32.min((w - reserve).max(inspector_min)));
        let available = w - right;
        let left = if self.collapsed || available < 568. {
            0.
        } else {
            self.left.clamp(138., 364f32.min(available - 422.))
        };
        let split = x + available;
        Columns {
            left: (left > 0.).then(|| Rect::xywh(x, y, left, h)),
            center: Rect::xywh(x + left, y, available - left, h),
            right: Rect::xywh(split, y, right, h),
            left_handle: (left > 0.).then(|| Rect::xywh(x + left - 4., y, 8., h)),
            right_handle: Rect::xywh(split - 4., y, 8., h),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub area: Rect,
    pub pixels: [u32; 2],
    pub zoom: f32,
    pub pan: [f32; 2],
}
impl Canvas {
    pub fn new(area: Rect, pixels: [u32; 2]) -> Option<Self> {
        if pixels.contains(&0) || !area.size().iter().all(|v| *v > 0. && v.is_finite()) {
            return None;
        }
        Some(Self {
            area,
            pixels,
            zoom: 1.,
            pan: [0.; 2],
        })
    }
    pub fn scale(self) -> f32 {
        let [w, h] = self.area.size();
        (w / self.pixels[0] as f32).min(h / self.pixels[1] as f32) * self.zoom
    }
    pub fn bounds(self) -> Rect {
        let [x, y] = self.area.center();
        let [w, h] = self.pixels.map(|v| v as f32 * self.scale());
        Rect::xywh(x - w * 0.5 + self.pan[0], y - h * 0.5 + self.pan[1], w, h)
    }
    /// The inverse is half open. A letterbox bar never selects the nearest edge.
    pub fn pixel(self, p: [f32; 2]) -> Option<[u32; 2]> {
        let r = self.bounds();
        if !self.area.contains(p) || !r.contains(p) {
            return None;
        }
        Some(std::array::from_fn(|i| {
            (((p[i] - r.min[i]) / self.scale()) as u32).min(self.pixels[i] - 1)
        }))
    }
    pub fn point(self, p: [u32; 2]) -> [f32; 2] {
        let r = self.bounds();
        std::array::from_fn(|i| r.min[i] + (p[i] as f32 + 0.5) * self.scale())
    }
    pub fn pan_by(&mut self, delta: [f32; 2]) {
        let image = self.bounds().size();
        let area = self.area.size();
        self.pan = std::array::from_fn(|i| {
            let limit = ((image[i] - area[i]) * 0.5).max(0.);
            (self.pan[i] + delta[i]).clamp(-limit, limit)
        });
    }
    pub fn zoom_at(&mut self, p: [f32; 2], factor: f32) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let old = self.zoom;
        let center = self.bounds().center();
        self.zoom = (self.zoom * factor).clamp(1., 32.);
        self.pan_by(std::array::from_fn(|i| {
            (p[i] - center[i]) * (1. - self.zoom / old)
        }));
    }
    pub fn fit(&mut self) {
        self.pan = [0.; 2];
        self.zoom = 1.;
    }
}

/// A clipped vertical document, in logical units. User scrolling and explicit
/// caret-following are independent so a wheel can read past the selection.
#[derive(Clone, Copy, Default)]
pub struct Scroll {
    offset: f32,
    viewport: f32,
    content: f32,
}
impl Scroll {
    pub fn offset(self) -> f32 {
        self.offset
    }
    pub fn resize(&mut self, viewport: f32, content: f32) {
        self.viewport = viewport.max(0.);
        self.content = content.max(self.viewport);
        self.by(0.);
    }
    pub fn by(&mut self, delta: f32) {
        if delta.is_finite() {
            self.offset = (self.offset + delta).clamp(0., self.content - self.viewport);
        }
    }
    pub fn reveal(&mut self, top: f32, bottom: f32) {
        let start = self.offset.min(top).max(bottom - self.viewport);
        self.by(start - self.offset);
    }
    pub fn thumb(self, track: Rect) -> Option<Rect> {
        if self.content <= self.viewport {
            return None;
        }
        let [w, h] = track.size();
        let length = (h * self.viewport / self.content).max(14.).min(h);
        let top = (h - length) * self.offset / (self.content - self.viewport);
        Some(Rect::xywh(track.min[0], track.min[1] + top, w, length))
    }
}

/// The order of a view and the keys of the selected items are independent.
#[derive(Clone, Debug)]
pub struct Selection<K> {
    pub keys: BTreeSet<K>,
    anchor: Option<K>,
}
impl<K> Default for Selection<K> {
    fn default() -> Self {
        Self {
            keys: BTreeSet::new(),
            anchor: None,
        }
    }
}
impl<K: Ord + Clone> Selection<K> {
    pub fn select(
        &mut self,
        key: K,
        items: impl IntoIterator<Item = K>,
        toggle: bool,
        extend: bool,
    ) {
        if !toggle {
            self.keys.clear();
        }
        if extend && let Some(a) = self.anchor.as_ref() {
            let ordered: Vec<_> = items.into_iter().collect();
            if let (Some(i), Some(j)) = (
                ordered.iter().position(|v| v == a),
                ordered.iter().position(|v| v == &key),
            ) {
                self.keys
                    .extend(ordered[i.min(j)..=i.max(j)].iter().cloned());
                return;
            }
        }
        self.anchor = Some(key.clone());
        if !toggle || !self.keys.remove(&key) {
            self.keys.insert(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letterbox_zoom_and_pointer_round_trip() {
        let mut canvas = Canvas::new(Rect::xywh(130., 46., 800., 600.), [1280, 720]).unwrap();
        assert_eq!(canvas.pixel([390., 60.]), None);
        let pixel = [438, 304];
        let p = canvas.point(pixel);
        canvas.zoom_at(p, 2.);
        assert_eq!(canvas.pixel(p), Some(pixel));
        canvas.pan_by([260., -103.]);
        assert_eq!(canvas.pixel(canvas.point(pixel)), Some(pixel));
        canvas.fit();
        assert_eq!(canvas.point(pixel), p);
    }
    #[test]
    fn scroll_reaches_both_ends_and_reclamps_when_content_changes() {
        let mut s = Scroll::default();
        s.resize(120., 900.);
        let bar = Rect::xywh(7., 2., 3., 120.);
        s.reveal(880., 900.);
        assert_eq!(s.thumb(bar).unwrap().max, bar.max);
        s.by(-1000.);
        assert_eq!(s.thumb(bar).unwrap().min, bar.min);
        s.resize(120., 110.);
        assert!(s.thumb(bar).is_none());
    }

    #[test]
    fn temporary_reflow_preserves_user_widths() {
        let panels = Panels::default();
        let at = |w| panels.layout(Rect::xywh(0., 0., w, 680.));
        assert!(at(820.).left.is_none());
        assert_eq!(at(1400.).left.unwrap().size()[0], panels.left);
        assert!(at(700.).center.size()[0] > 0.);
    }
    #[test]
    fn range_selection_survives_round_trip_and_removal() {
        let mut s = Selection::default();
        s.select(5, 0..9, false, false);
        s.select(3, 0..9, false, true);
        s.select(4, 0..9, true, false);
        assert_eq!(s.keys, BTreeSet::from([3, 5]));
        s.select(7, 5..9, false, true);
        assert_eq!(s.keys, BTreeSet::from([7]));
    }
}
