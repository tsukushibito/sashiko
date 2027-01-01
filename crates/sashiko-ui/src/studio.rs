//! A styled interaction layer on Screen and DisplayList. Rebuild on a model,
//! theme, layout or input change; reuse the list while a scene moves behind it.
use crate::{
    DisplayList, Draw, ImageId, Paint, Rect,
    editor::TextEditor,
    style::{Color, Role, State, Style, Theme},
    text::{Rasterization, TextEngine, TextError, TextLayout},
    widgets::{Axis, Element, Gauge, Input, ProgressBar, Response, Screen, Spinner, ViewError},
};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

#[derive(Debug)]
pub enum StudioError {
    Text(TextError),
    View(ViewError),
    Capacity,
}
impl std::fmt::Display for StudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "studio layout: {self:?}")
    }
}
impl std::error::Error for StudioError {}

#[derive(Clone, Copy, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct Button<A> {
    pub action: A,
    pub role: Role,
    pub selected: bool,
    pub enabled: bool,
    pub style: Option<Style>,
}
impl<A> Button<A> {
    pub fn new(action: A, role: Role) -> Self {
        Self {
            action,
            role,
            selected: false,
            enabled: true,
            style: None,
        }
    }
    pub fn selected(mut self, v: bool) -> Self {
        self.selected = v;
        self
    }
    pub fn enabled(mut self, v: bool) -> Self {
        self.enabled = v;
        self
    }
    pub fn styled(mut self, style: Style) -> Self {
        self.style = Some(style);
        self
    }
}
pub struct Studio<A> {
    pub theme: Theme,
    pub clip: Rect,
    pub size: [f32; 2],
    text: TextEngine,
    family: String,
    layouts: Vec<Arc<TextLayout>>,
    labels: HashMap<(u32, u32), HashMap<String, Arc<TextLayout>>>,
    screen: Screen<A>,
    elements: Vec<Element<A>>,
    modal: Option<usize>,
    list: DisplayList,
    overflow: bool,
    error: Option<StudioError>,
    hover: Option<A>,
    keyboard: bool,
}

impl<A: Copy + Hash + Eq> Studio<A> {
    pub fn new(mut text: TextEngine, family: &str, controls: usize, draws: usize) -> Self {
        text.set_rasterization(Rasterization::SignedDistance);
        Self {
            theme: Theme::default(),
            clip: Rect::UNIT,
            size: [1.; 2],
            text,
            family: family.into(),
            layouts: Vec::with_capacity(controls),
            labels: HashMap::new(),
            screen: Screen::with_capacity(controls, controls),
            elements: Vec::with_capacity(controls),
            modal: None,
            list: DisplayList::with_capacity(draws),
            overflow: false,
            error: None,
            hover: None,
            keyboard: false,
        }
    }
    pub fn list(&self) -> &DisplayList {
        &self.list
    }
    pub fn layouts(&self) -> impl Iterator<Item = &TextLayout> {
        self.layouts.iter().map(AsRef::as_ref)
    }
    pub fn action_at(&self, p: [f32; 2]) -> Option<A> {
        self.screen.action_at(p)
    }
    pub fn focus(&self) -> Option<A> {
        self.screen.focused_action()
    }
    pub fn input(&mut self, event: Input) -> Response<A> {
        match event {
            Input::Move(p) | Input::Press(p) | Input::Release(p) => {
                self.hover = self.screen.action_at(p);
                self.keyboard = false;
            }
            Input::FocusNext | Input::FocusPrevious | Input::Navigate(_) => self.keyboard = true,
            Input::Cancel => self.hover = None,
            _ => {}
        }
        self.screen.input(event)
    }
    pub fn begin(&mut self, size: [f32; 2], theme: Theme) {
        self.theme = theme;
        self.size = size;
        self.clip = Rect {
            min: [0.; 2],
            max: size,
        };
        self.modal = None;
        self.list.draws.clear();
        self.overflow = false;
        self.error = None;
        self.layouts.clear();
        self.elements.clear();
        self.elements
            .push(Element::panel(0, None, size, Axis::Row, [0.; 4]));
    }
    /// A modal paints above earlier commands and isolates all subsequent controls.
    pub fn modal(&mut self) {
        self.modal = Some(self.elements.len());
        self.elements.push(
            Element::panel(u64::MAX, Some(0), self.size, Axis::Column, [0.; 4]).placed(Rect {
                min: [0.; 2],
                max: self.size,
            }),
        );
    }
    pub fn finish(&mut self) -> Result<(), StudioError> {
        if let Some(e) = self.error.take() {
            return Err(e);
        }
        if self.overflow {
            return Err(StudioError::Capacity);
        }
        self.screen
            .update(&self.elements, self.size)
            .map_err(StudioError::View)?;
        self.screen
            .set_modal(self.modal)
            .map_err(StudioError::View)?;
        // A resize can generate many different wrap widths. Retain only
        // referenced labels once the small cache fills.
        if self.labels.len() > 32 || self.labels.values().map(HashMap::len).sum::<usize>() > 512 {
            self.labels.retain(|_, group| {
                group.retain(|_, l| Arc::strong_count(l) > 1);
                !group.is_empty()
            });
            self.text.retain_in_use();
        }
        Ok(())
    }
    pub fn draw(&mut self, r: Rect, paint: Paint) {
        if let Some(clip) = r.intersection(self.clip) {
            if self.list.draws.len() >= self.list.limit {
                self.overflow = true;
                return;
            }
            self.list.draws.push(Draw {
                bounds: r,
                clip: Some(clip),
                paint,
            });
        }
    }
    pub fn fill(&mut self, r: Rect, c: Color) {
        self.draw(r, Paint::Fill(c));
    }
    pub fn gauge(&mut self, r: Rect, gauge: Gauge) {
        match gauge.validate() {
            Ok(()) => gauge.paint(r, |rect, color| self.fill(rect, color)),
            Err(e) => self.error = Some(StudioError::View(e)),
        }
    }
    pub fn progress_bar(&mut self, r: Rect, progress: ProgressBar) {
        match progress.validate() {
            Ok(()) => progress.paint(r, |rect, color| self.fill(rect, color)),
            Err(e) => self.error = Some(StudioError::View(e)),
        }
    }
    pub fn spinner(&mut self, r: Rect, spinner: Spinner) {
        spinner.paint(r, |rect, color| self.fill(rect, color));
    }
    pub fn panel(&mut self, r: Rect, color: Color, radius: f32) {
        self.draw(
            r,
            Paint::Rounded {
                color,
                radius,
                stroke: 0.,
            },
        );
    }
    pub fn border(&mut self, r: Rect, color: Color, radius: f32, width: f32) {
        self.draw(
            r,
            Paint::Rounded {
                color,
                radius,
                stroke: width,
            },
        );
    }
    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Color) {
        let bounds = Rect {
            min: [from[0].min(to[0]), from[1].min(to[1])],
            max: [from[0].max(to[0]), from[1].max(to[1])],
        }
        .inset(-0.5 * width - 1.);
        self.draw(
            bounds,
            Paint::Line {
                from,
                to,
                width,
                color,
            },
        );
    }
    pub fn photo(&mut self, r: Rect, id: u64, radius: f32) {
        self.draw(
            r,
            Paint::Texture {
                image: ImageId::Asset(id),
                uv: Rect::UNIT,
                srgb: true,
                radius,
                tint: [1.; 4],
            },
        );
    }
    pub fn card(&mut self, r: Rect, s: Style) {
        if s.background[3] > 0. {
            self.panel(r, s.background, s.radius);
        }
        if s.width > 0. {
            self.border(r, s.border, s.radius, s.width);
        }
    }
    pub fn region(&mut self, r: Rect, action: A, enabled: bool) {
        let Some(visible) = r.intersection(self.clip) else {
            return;
        };
        let mut h = DefaultHasher::new();
        action.hash(&mut h);
        self.elements.push(
            Element::button(
                h.finish(),
                self.modal.unwrap_or(0),
                visible.size(),
                action,
                enabled,
            )
            .placed(visible),
        );
    }
    pub fn control(&mut self, r: Rect, button: Button<A>) -> Color {
        let action = button.action;
        let state = State {
            selected: button.selected,
            disabled: !button.enabled,
            hover: self.hover == Some(action),
            pressed: self.screen.pressed_action() == Some(action),
            focused: self.keyboard && self.focus() == Some(action),
        };
        let s = button
            .style
            .unwrap_or_else(|| self.theme.resolve(button.role, state));
        self.region(r, action, button.enabled);
        self.card(r, s);
        s.foreground
    }
    pub fn button(&mut self, r: Rect, button: Button<A>, label: &str) {
        let color = self.control(r, button);
        self.label(r, label, self.theme.text_size, color, Align::Center);
    }
    pub fn text_layout(
        &mut self,
        text: &str,
        size: f32,
        wrap: Option<f32>,
    ) -> Option<Arc<TextLayout>> {
        let key = (size.to_bits(), wrap.unwrap_or_default().to_bits());
        let group = self.labels.entry(key).or_default();
        if let Some(l) = group.get(text) {
            return Some(Arc::clone(l));
        }
        let line = (size * 1.54).ceil();
        match self.text.prepare(text, &self.family, size, line, wrap) {
            Ok(layout) => {
                let l = Arc::new(layout);
                group.insert(text.into(), Arc::clone(&l));
                Some(l)
            }
            Err(e) => {
                self.error = Some(StudioError::Text(e));
                None
            }
        }
    }
    pub fn text(&mut self, origin: [f32; 2], clip: Rect, layout: Arc<TextLayout>, color: Color) {
        let Some(clip) = self.clip.intersection(clip) else {
            return;
        };
        for draw in layout.colored(origin, Some(clip), color) {
            if draw.bounds.intersection(clip).is_none() {
                continue;
            }
            if self.list.draws.len() >= self.list.limit {
                self.overflow = true;
                break;
            }
            self.list.draws.push(draw);
        }
        self.layouts.push(layout);
    }
    pub fn label(&mut self, r: Rect, label: &str, size: f32, color: Color, align: Align) {
        if label.is_empty() || r.intersection(self.clip).is_none() {
            return;
        }
        let Some(l) = self.text_layout(label, size, None) else {
            return;
        };
        let l = if l.size()[0] > r.size()[0] {
            // Shorten at a grapheme boundary. Measuring the shaped prefix
            // handles proportional Latin and Japanese in a single row.
            use unicode_segmentation::UnicodeSegmentation;
            let mut end = 0;
            let mut candidate = String::new();
            let mut fitted = None;
            for g in label.graphemes(true) {
                end += g.len();
                candidate.clear();
                candidate.push_str(&label[..end]);
                candidate.push('…');
                let Some(next) = self.text_layout(&candidate, size, None) else {
                    return;
                };
                if next.size()[0] > r.size()[0] {
                    break;
                }
                fitted = Some(next);
            }
            fitted.unwrap_or(l)
        } else {
            l
        };
        let [w, h] = l.size();
        let x = match align {
            Align::Left => r.min[0],
            Align::Center => r.center()[0] - w * 0.5,
            Align::Right => r.max[0] - w,
        };
        self.text([x, (r.center()[1] - h * 0.5).round()], r, l, color);
    }

    /// IME preedit and the caret use the exact shaped run that is painted.
    pub fn editor_layout(
        &mut self,
        editor: &TextEditor,
        size: f32,
        width: f32,
    ) -> Option<Arc<TextLayout>> {
        let (anchor, caret) = editor.display_selection();
        let text = editor.display_parts().concat();
        match self.text.prepare_editor(
            &text,
            &self.family,
            [size, (size * 1.55).ceil()],
            width.max(1.),
            anchor,
            caret,
        ) {
            Ok(l) => Some(Arc::new(l)),
            Err(e) => {
                self.error = Some(StudioError::Text(e));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Scheme, Shape};

    #[test]
    fn indicators_share_the_clip_and_report_invalid_readings_at_finish() {
        let font = include_bytes!("../fonts/NotoSansJP-Regular.otf");
        let text = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
        let mut ui = Studio::<()>::new(text, "Noto Sans JP", 1, 4 + Spinner::DRAWS);
        ui.begin([100., 64.], Theme::default());
        ui.clip = Rect::xywh(0., 0., 50., 64.);
        ui.gauge(Rect::xywh(0., 0., 100., 8.), Gauge::new(3., 10.));
        ui.progress_bar(Rect::xywh(0., 8., 100., 8.), ProgressBar::new(0.75));
        ui.spinner(
            Rect::xywh(32., 16., 36., 36.),
            Spinner::new(std::time::Duration::ZERO),
        );
        ui.finish().unwrap();
        let draws = ui.list().draws();
        assert_eq!(draws[1].clip.unwrap().max[0], 30.);
        assert_eq!(draws[3].clip.unwrap().max[0], 50.);
        assert!((5..4 + Spinner::DRAWS).contains(&draws.len()));
        assert!(draws[4..].iter().all(|d| d.clip.unwrap().max[0] <= 50.));
        ui.begin([100., 64.], Theme::default());
        ui.gauge(Rect::UNIT, Gauge::new(3., -1.));
        assert!(matches!(
            ui.finish(),
            Err(StudioError::View(ViewError::InvalidIndicator))
        ));
    }

    #[test]
    fn theme_change_during_capture_preserves_action_and_sdf_mask() {
        let font = include_bytes!("../fonts/NotoSansJP-Regular.otf");
        let text = TextEngine::new("ja-JP", [font.to_vec()]).unwrap();
        let mut ui = Studio::new(text, "Noto Sans JP", 10, 24);
        let make = |ui: &mut Studio<u8>, theme: Theme| {
            ui.begin([360., 280.], theme);
            ui.button(
                Rect::xywh(8., 6., 140., 40.),
                Button::new(7, Role::Primary),
                "地形",
            );
            ui.finish().unwrap();
            let Paint::Distance { glyph, .. } = ui.list().draws()[1].paint else {
                panic!()
            };
            (ui.list().draws()[0].paint, glyph)
        };
        let before = make(&mut ui, Theme::default());
        ui.input(Input::Press([20., 15.]));
        let after = make(&mut ui, Theme::new(Scheme::Light, Shape::Square));
        assert_ne!(before.0, after.0);
        assert_eq!(before.1, after.1);
        assert_eq!(ui.input(Input::Release([20., 15.])).action, Some(7));
    }
}
