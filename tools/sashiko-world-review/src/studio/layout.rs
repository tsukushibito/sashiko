//! Logical coordinates. A resize relays out the panels without changing the
//! pixel grid, edit selection or the camera used for an existing annotation.
mod dialog;
mod inspector;
mod map;
mod sections;
mod viewport;
use map::map_margins;

use super::{Action as A, Desk, Drag, Modal, Subject, View, pictures};
use crate::{Decision, Result, invalid};
use sashiko_ui::{
    ImageId, Paint, Rect,
    studio::{Align, Button, Studio},
    style::{Color, Role, mix, opacity, rgb},
};

type Ui = Studio<A>;
const R: fn(f32, f32, f32, f32) -> Rect = Rect::xywh;
const HEAD: f32 = 58.;
const FOOT: f32 = 30.;
fn left(ui: &mut Ui, r: Rect, text: &str, size: f32, c: Color) {
    ui.label(r, text, size, c, Align::Left);
}
fn center(ui: &mut Ui, r: Rect, text: &str, size: f32, c: Color) {
    ui.label(r, text, size, c, Align::Center);
}
fn right(ui: &mut Ui, r: Rect, text: &str, size: f32, c: Color) {
    ui.label(r, text, size, c, Align::Right);
}
fn button(ui: &mut Ui, r: Rect, a: A, role: Role, label: &str, enabled: bool) {
    ui.button(r, Button::new(a, role).enabled(enabled), label);
}
fn tab(ui: &mut Ui, r: Rect, a: A, label: &str, selected: bool, enabled: bool) {
    ui.button(
        r,
        Button::new(a, Role::Tab)
            .selected(selected)
            .enabled(enabled),
        label,
    );
}
fn dot(ui: &mut Ui, [x, y]: [f32; 2], size: f32, c: Color) {
    ui.panel(R(x - size / 2., y - size / 2., size, size), c, size / 2.);
}
fn path(ui: &mut Ui, [x, y]: [f32; 2], points: &[[f32; 2]], width: f32, c: Color) {
    for pair in points.windows(2) {
        let [a, b] = pair[0];
        let [s, t] = pair[1];
        ui.line([a + x, b + y], [s + x, t + y], width, c);
    }
}
fn arrow(ui: &mut Ui, r: Rect, a: A, vertical: bool, positive: bool, enabled: bool) {
    let color = ui.control(r, Button::new(a, Role::Ghost).enabled(enabled));
    let d = if positive { 2. } else { -2. };
    let v = if vertical {
        [[-4., -d], [0., d], [4., -d]]
    } else {
        [[-d, -4.], [d, 0.], [-d, 4.]]
    };
    path(ui, r.center(), &v, 1.6, color);
}
fn decision(ui: &Ui, d: Decision) -> (&'static str, Color) {
    let p = ui.theme.colors;
    match d {
        Decision::Waiting => ("提案待ち", p.muted),
        Decision::Pending => ("保留", p.warning),
        Decision::Accepted => ("採用", p.success),
        Decision::Rejected => ("却下", p.error),
        Decision::Rework => ("再修正", p.info),
    }
}

impl Desk {
    pub fn prepare(&mut self, size: [f32; 2]) -> Result<bool> {
        if !size.iter().all(|s| s.is_finite() && *s > 0.) {
            return Err(invalid("invalid UI size"));
        }
        let [w, h] = [size[0].max(920.), size[1].max(650.)];
        if !self.changed && self.ui.size == [w, h] {
            return Ok(false);
        }
        self.ui.begin([w, h], self.local.prefs.style());
        self.field = None;
        let p = self.ui.theme.colors;
        self.ui.fill(R(0., 0., w, h), p.canvas);
        self.header(w);
        let area = R(0., HEAD, w, h - HEAD - FOOT);
        let cols = self.local.prefs.panels().layout(area);
        if let Some(r) = cols.left {
            self.navigator(r);
        }
        self.viewport(cols.center);
        self.inspector(cols.right);
        for (r, a, drag) in [
            (cols.left_handle, A::Left, Drag::Left),
            (Some(cols.right_handle), A::Right, Drag::Right),
        ] {
            if let Some(r) = r {
                let active = self.drag == Some(drag) || r.contains(self.cursor);
                self.ui.region(r, a, true);
                let x = r.center()[0];
                self.ui.fill(
                    R(x - 1., r.min[1], if active { 2. } else { 1. }, r.size()[1]),
                    if active { p.accent } else { p.line },
                );
                self.ui.panel(
                    R(x - 1.5, r.center()[1] - 13., 3., 26.),
                    if active { p.accent } else { p.subtle },
                    1.5,
                );
            }
        }
        self.footer(w, h - FOOT);
        if let Some(modal) = self.modal {
            self.dialog(modal);
        } else if self.busy() {
            let text = if self
                .jobs
                .front()
                .is_some_and(|(j, _)| matches!(j, super::Job::Original))
            {
                "視点と地形を保存しています".into()
            } else {
                format!("比較画像を作成中    残り {} 視点", self.jobs.len())
            };
            let [x, y] = self.canvas.area.center();
            let r = R(x - 135., y - 23., 270., 46.);
            self.ui.modal();
            self.ui.panel(r, p.panel, self.ui.theme.radius);
            self.ui.border(r, p.line, self.ui.theme.radius, 1.);
            center(&mut self.ui, r, &text, 14., p.text);
        }
        self.ui.finish().map_err(invalid)?;
        self.changed = false;
        Ok(true)
    }
    fn header(&mut self, w: f32) {
        let ui = &mut self.ui;
        let p = ui.theme.colors;
        ui.fill(R(0., 0., w, HEAD), p.panel);
        ui.fill(R(0., HEAD - 1., w, 1.), p.line);
        let origin = [29., 28.];
        for (i, y) in [-7., 0., 7.].into_iter().enumerate() {
            path(
                ui,
                origin,
                &[[-12., y + 3.], [0., y - 3.], [12., y + 3.]],
                2.8,
                opacity(p.accent, 1. - i as f32 * 0.2),
            );
        }
        left(ui, R(52., 0., 90., HEAD), "Sashiko", 18., p.text);
        ui.fill(R(136., 19., 1., 20.), p.line);
        left(ui, R(156., 0., 135., HEAD), "ワールドレビュー", 15., p.text);
        let title = R(304., 12., (w - 720.).clamp(140., 310.), 34.);
        let color = ui.control(title, Button::new(A::Cases, Role::Button));
        left(
            ui,
            R(title.min[0] + 13., 12., title.size()[0] - 42., 34.),
            &self.review.data.title,
            13.,
            color,
        );
        path(
            ui,
            [title.max[0] - 16., 29.],
            &[[-4., -2.], [0., 2.], [4., -2.]],
            1.6,
            color,
        );
        button(
            ui,
            R(w - 377., 12., 72., 34.),
            A::Help,
            Role::Ghost,
            "操作方法",
            true,
        );
        let settings = R(w - 298., 12., 104., 34.);
        let c = ui.control(settings, Button::new(A::Settings, Role::Button));
        for (i, color) in [p.accent, p.info, p.warning].into_iter().enumerate() {
            dot(ui, [settings.min[0] + 16. + i as f32 * 6., 29.], 8., color);
        }
        center(ui, R(w - 261., 12., 61., 34.), "外観", 13., c);
        let copy = R(w - 180., 12., 164., 34.);
        let c = ui.control(
            copy,
            Button::new(A::Prompt, Role::Button).enabled(!self.review.data.instructions.is_empty()),
        );
        ui.border(R(w - 166., 21., 11., 13.), c, 2., 1.4);
        ui.border(R(w - 162., 25., 11., 13.), c, 2., 1.4);
        center(ui, R(w - 147., 12., 124., 34.), "Codex 用にコピー", 13., c);
    }
    fn footer(&mut self, w: f32, y: f32) {
        let ui = &mut self.ui;
        let p = ui.theme.colors;
        ui.fill(R(0., y, w, FOOT), p.panel);
        ui.fill(R(0., y, w, 1.), p.line);
        let d = &self.review.data;
        dot(
            ui,
            [18., y + 15.],
            6.,
            if self.conflict { p.error } else { p.success },
        );
        left(ui, R(30., y, w - 456., FOOT), &self.status, 12., p.muted);
        let state = if d.published.is_some() {
            "確定済み"
        } else if self.pending_save.is_some() {
            "保存中"
        } else if self.dirty || self.local.has_edits() {
            "下書きあり"
        } else {
            "同期済み"
        };
        right(
            ui,
            R(w - 405., y, 388., FOOT),
            &format!(
                "{state}     /     r{}     ·     {}     ·     {} × {}",
                d.revision, self.backend, self.pose.extent[0], self.pose.extent[1]
            ),
            12.,
            p.subtle,
        );
    }
    fn navigator(&mut self, r: Rect) {
        let ui = &mut self.ui;
        let p = ui.theme.colors;
        let [x, y] = r.min;
        let [w, h] = r.size();
        let d = &self.review.data;
        ui.fill(r, p.panel);
        left(ui, R(x + 16., y, w - 54., 54.), "保存視点", 15., p.text);
        right(
            ui,
            R(x + w - 61., y, 44., 54.),
            &format!("{:02}", d.frames.len()),
            13.,
            p.subtle,
        );
        if d.frames.is_empty() {
            let b = R(x + 14., y + 56., w - 28., 126.);
            ui.panel(b, p.surface, ui.theme.radius);
            let [cx, cy] = [b.center()[0], b.min[1] + 35.];
            ui.border(R(cx - 15., cy - 10., 30., 20.), p.subtle, 4., 1.5);
            ui.border(R(cx - 6., cy - 6., 12., 12.), p.subtle, 6., 1.5);
            ui.line([cx - 6., cy - 14.], [cx + 6., cy - 14.], 2., p.subtle);
            center(
                ui,
                R(x + 10., cy + 20., w - 20., 23.),
                "撮影した視点が",
                12.,
                p.muted,
            );
            center(
                ui,
                R(x + 10., cy + 41., w - 20., 23.),
                "ここに並びます",
                12.,
                p.muted,
            );
            return;
        }
        let side = (w - 38.).min(244.);
        let row = side * 9. / 16. + 44.;
        let page = (((h - 100.) / row) as usize).clamp(1, pictures::ROWS);
        for (i, (key, f)) in d
            .frames
            .iter()
            .enumerate()
            .skip(self.frames_start)
            .take(page)
        {
            let j = i - self.frames_start;
            let y = y + 54. + j as f32 * row;
            let active = key == &self.draft.note.frame;
            let card = R(x + 11., y, w - 22., row - 7.);
            let fg = ui.control(card, Button::new(A::Frame(i), Role::Row).selected(active));
            let image = R(x + (w - side) * 0.5, y + 7., side, side * 9. / 16.);
            let rows = pictures::ROWS as f32;
            ui.draw(
                image,
                Paint::Texture {
                    image: ImageId::Asset(pictures::SHEET),
                    uv: R(0., j as f32 / rows, 1., 1. / rows),
                    srgb: true,
                    radius: ui.theme.radius.min(5.),
                    tint: [1.; 4],
                },
            );
            let y = image.max[1] + 1.;
            left(ui, R(x + 19., y, 52., 26.), key, 12., fg);
            let count = d
                .instructions
                .values()
                .filter(|i| i.note.frame == *key)
                .count();
            let label = if self.local.has_new(key) {
                "下書き".into()
            } else if count > 0 {
                format!("{count} 件")
            } else if f.viewpoint.terrain_only {
                "地形".into()
            } else {
                "全体".into()
            };
            right(
                ui,
                R(x + w - 77., y, 57., 26.),
                &label,
                12.,
                if active { p.accent } else { p.muted },
            );
        }
        let y = r.max[1] - 40.;
        arrow(
            ui,
            R(x + 10., y, 32., 30.),
            A::Previous,
            false,
            false,
            self.frames_start > 0,
        );
        arrow(
            ui,
            R(x + w - 42., y, 32., 30.),
            A::Next,
            false,
            true,
            self.frames_start + page < d.frames.len(),
        );
        center(
            ui,
            R(x + 40., y, w - 80., 30.),
            &format!("{} / {}", self.frames_start + 1, d.frames.len()),
            12.,
            p.muted,
        );
    }
}
