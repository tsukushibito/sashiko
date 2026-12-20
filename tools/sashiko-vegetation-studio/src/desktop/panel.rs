//! Layout is rebuilt only when UI state changes. Hit testing uses the same
//! logical rectangles as painting, including after a DPI change.
mod inspector;
mod meadow;
mod toolbar;

use super::{
    Result,
    editor::{Action, Editor},
};
use sashiko_ui::{
    DisplayList, Draw, ImageId, Paint, Rect,
    text::{TextEngine, TextLayout},
};

pub const LIMIT: usize = 2048;
pub const WIDTH: f32 = 326.;
pub const MIN: [f32; 2] = [1160., 776.];
const DARK: u32 = 0x142522;
const PANEL: u32 = 0x1b302c;
const BUTTON: u32 = 0x2a423d;
const LIGHT: u32 = 0xf5f6ed;
const MUTED: u32 = 0xb0c6be;
const GREEN: u32 = 0xbce593;
const GOLD: u32 = 0xfacf78;

pub(super) fn rgba(rgb: u32) -> [f32; 4] {
    let channel = |shift: u32| {
        let s = ((rgb >> shift) & 255) as f32 / 255.;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    [channel(16), channel(8), channel(0), 1.]
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::xywh(x, y, w, h)
}

pub struct Panel {
    text: TextEngine,
    pub layouts: Vec<TextLayout>,
    pub list: DisplayList,
    draws: Vec<Draw>,
    hit: Vec<(Rect, Action)>,
    hover: Option<Action>,
    pub size: [f32; 2],
}

impl Panel {
    pub fn new(font: &std::path::Path) -> Result<Self> {
        let text =
            TextEngine::new("ja-JP", [std::fs::read(font)?]).map_err(|e| format!("{e:?}"))?;
        Ok(Self {
            text,
            layouts: Vec::new(),
            list: DisplayList::with_capacity(LIMIT),
            draws: Vec::with_capacity(LIMIT),
            hit: Vec::new(),
            hover: None,
            size: MIN,
        })
    }
    pub fn target(&self, p: [f32; 2]) -> Option<(Rect, Action)> {
        self.hit.iter().rev().find(|(r, _)| r.contains(p)).copied()
    }
    fn paint(&mut self, bounds: Rect, paint: Paint) {
        self.draws.push(Draw {
            bounds,
            clip: None,
            paint,
        });
    }
    fn fill(&mut self, r: Rect, color: u32, radius: f32) {
        self.paint(
            r,
            Paint::Rounded {
                color: rgba(color),
                radius,
                stroke: 0.,
            },
        );
    }
    fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: u32) {
        let r = Rect {
            min: std::array::from_fn(|i| from[i].min(to[i])),
            max: std::array::from_fn(|i| from[i].max(to[i])),
        };
        self.paint(
            r.inset(-width),
            Paint::Line {
                from,
                to,
                width,
                color: rgba(color),
            },
        );
    }
    fn label(&mut self, r: Rect, txt: &str, px: f32, color: u32, center: bool) -> Result<()> {
        let layout = self
            .text
            .prepare(txt, "Noto Sans JP", px, px * 1.4, None)
            .or_else(|_| self.text.prepare("...", "Noto Sans JP", px, px * 1.4, None))
            .map_err(|e| format!("{e:?}"))?;
        let [w, h] = layout.size();
        let x = if center {
            r.center()[0] - w * 0.5
        } else {
            r.min[0]
        };
        self.draws.extend(layout.colored(
            [x.round(), (r.center()[1] - h * 0.5).round()],
            Some(r),
            rgba(color),
        ));
        self.layouts.push(layout);
        Ok(())
    }
    fn button(&mut self, r: Rect, title: &str, a: Action, on: bool) -> Result<()> {
        self.hit.push((r, a));
        let hovered = self.hover == Some(a);
        let color = match (on, hovered) {
            (true, true) => 0xdaf7b9,
            (true, _) => GREEN,
            (_, true) => 0x44645a,
            _ => BUTTON,
        };
        self.fill(r, color, 6.);
        self.label(r, title, 14., if on { DARK } else { LIGHT }, true)
    }

    pub fn prepare(&mut self, e: &Editor, size: [f32; 2]) -> Result<()> {
        self.size = size;
        self.hover = e.hover;
        self.draws.clear();
        self.layouts.clear();
        self.hit.clear();
        let [w, h] = size;
        self.paint(rect(0., 0., w, h), Paint::Image(ImageId::Asset(0)));
        self.hit
            .push((rect(WIDTH, 60., w - WIDTH, h - 136.), Action::Canvas));
        if !e.meadow.clean {
            self.inspector(e)?;
            self.toolbar(e)?;
        }
        self.list
            .replace(&self.draws)
            .map_err(|e| format!("UI capacity {}", e.required))?;
        self.text.retain_in_use();
        Ok(())
    }
}
