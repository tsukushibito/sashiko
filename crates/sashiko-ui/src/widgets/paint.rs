//! Convert the committed screen to clipped commands in painter's order.
use super::{ControlKind, Screen, Widget};
use crate::{DisplayList, Draw, Paint, Rect};
use std::sync::Arc;

#[derive(Clone)]
pub struct NineSlice {
    /// Atlas regions in row-major order.
    pub regions: [crate::ImageId; 9],
    /// Logical left, top, right and bottom edge widths.
    pub borders: [f32; 4],
}

impl NineSlice {
    fn paint(&self, bounds: Rect, clip: Rect, list: &mut DisplayList) {
        let edges = |axis: usize| {
            let first = self.borders[axis] as f64;
            let last = self.borders[axis + 2] as f64;
            let extent = f64::from(bounds.max[axis]) - f64::from(bounds.min[axis]);
            let scale = (extent / (first + last)).min(1.);
            [
                bounds.min[axis],
                bounds.min[axis] + (first * scale) as f32,
                bounds.max[axis] - (last * scale) as f32,
                bounds.max[axis],
            ]
        };
        let x = edges(0);
        let y = edges(1);
        for (i, image) in self.regions.iter().enumerate() {
            let col = i % 3;
            let row = i / 3;
            let tile = Rect {
                min: [x[col], y[row]],
                max: [x[col + 1], y[row + 1]],
            };
            if let Some(clip) = tile.intersection(clip) {
                list.draws.push(Draw {
                    bounds: tile,
                    clip: Some(clip),
                    paint: Paint::Image(*image),
                });
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct ButtonTheme {
    pub normal: [f32; 4],
    pub focused: [f32; 4],
    pub pressed: [f32; 4],
    pub disabled: [f32; 4],
}

impl Default for ButtonTheme {
    fn default() -> Self {
        Self {
            normal: [0.12, 0.28, 0.38, 1.],
            focused: [0.18, 0.4, 0.55, 1.],
            pressed: [0.08, 0.18, 0.25, 1.],
            disabled: [0.1, 0.1, 0.1, 1.],
        }
    }
}

impl<A> Widget<A> {
    pub(super) fn needs_repaint(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::Panel { color: a, .. }, Self::Panel { color: b, .. }) => a != b,
            (Self::Text(a), Self::Text(b)) => !Arc::ptr_eq(a, b),
            (Self::Image(a), Self::Image(b)) => a != b,
            (Self::Gauge(a), Self::Gauge(b)) => a != b,
            (Self::ProgressBar(a), Self::ProgressBar(b)) => a != b,
            (Self::Spinner(a), Self::Spinner(b)) => a != b,
            (Self::Control(a), Self::Control(b)) => {
                a.selected != b.selected
                    || a.enabled != b.enabled
                    || a.actions.len() != b.actions.len()
            }
            (Self::NineSlice(a), Self::NineSlice(b)) => !Arc::ptr_eq(a, b),
            (Self::Button { enabled: a, .. }, Self::Button { enabled: b, .. }) => a != b,
            _ => true,
        }
    }
}

impl<A: Copy> Screen<A> {
    pub fn set_button_theme(&mut self, theme: ButtonTheme) {
        self.paint_dirty |= self.theme != theme;
        self.theme = theme;
    }

    fn button_color(&self, i: usize, enabled: bool) -> [f32; 4] {
        if !enabled {
            self.theme.disabled
        } else if self.pressed == Some(i) {
            self.theme.pressed
        } else if self.focus == Some(i) {
            self.theme.focused
        } else {
            self.theme.normal
        }
    }

    pub fn paint(&mut self) -> &DisplayList {
        if !self.paint_dirty {
            return &self.list;
        }
        self.list.draws.clear();
        for (i, node) in self.nodes.iter().enumerate() {
            let Some(clip) = node.clip else { continue };
            let fill = |bounds: Rect, color| {
                if let Some(clip) = clip.intersection(bounds) {
                    self.list.draws.push(Draw {
                        bounds,
                        clip: Some(clip),
                        paint: Paint::Fill(color),
                    });
                }
            };
            let paint = match &node.element.widget {
                Widget::Gauge(gauge) => {
                    gauge.paint(node.bounds, fill);
                    continue;
                }
                Widget::ProgressBar(progress) => {
                    progress.paint(node.bounds, fill);
                    continue;
                }
                Widget::Spinner(spinner) => {
                    spinner.paint(node.bounds, fill);
                    continue;
                }
                Widget::Panel { color, .. } => Paint::Fill(*color),
                Widget::Control(c) => {
                    self.list.draws.push(Draw {
                        bounds: node.bounds,
                        clip: Some(clip),
                        paint: Paint::Fill(self.button_color(i, c.enabled)),
                    });
                    let mut mark = node.bounds;
                    let fraction = match c.kind {
                        ControlKind::Checkbox => c.selected as f32,
                        _ => (c.selected + 1) as f32 / c.actions.len() as f32,
                    };
                    mark.max[0] = mark.min[0] + (mark.max[0] - mark.min[0]) * fraction;
                    mark.min[1] += (mark.max[1] - mark.min[1]) * 0.7;
                    if let Some(clip) = clip.intersection(mark) {
                        self.list.draws.push(Draw {
                            bounds: mark,
                            clip: Some(clip),
                            paint: Paint::Fill(self.theme.focused),
                        });
                    }
                    continue;
                }
                Widget::NineSlice(slice) => {
                    slice.paint(node.bounds, clip, &mut self.list);
                    continue;
                }
                Widget::Image(id) => Paint::Image(*id),
                Widget::Text(layout) => {
                    self.list
                        .draws
                        .extend(layout.draws(node.bounds.min, Some(clip)));
                    continue;
                }
                Widget::Button { enabled, .. } => Paint::Fill(self.button_color(i, *enabled)),
            };
            self.list.draws.push(Draw {
                bounds: node.bounds,
                clip: Some(clip),
                paint,
            });
        }
        self.paint_dirty = false;
        &self.list
    }
}
