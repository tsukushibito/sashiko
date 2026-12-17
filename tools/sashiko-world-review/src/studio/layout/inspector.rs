use super::*;
use crate::Mode;

impl Desk {
    pub(super) fn inspector(&mut self, r: Rect) {
        let allowed = self.writable();
        let can_decide = self.can_decide();
        let can_save = self.can_save();
        let can_publish = self.can_publish();
        let ui = &mut self.ui;
        let p = ui.theme.colors;
        let [x, y] = r.min;
        let [w, h] = r.size();
        ui.fill(r, p.panel);
        let x = x + 17.;
        let w = w - 34.;
        let d = &self.review.data;
        let notes = &d.instructions;
        let key = self.draft.edit.as_ref();
        let item = key.and_then(|k| notes.get(k));
        let proposal = item.and_then(|i| i.proposal.as_ref());
        let bottom = r.max[1] - 68.;
        let bottom = if item.is_some() { bottom - 86. } else { bottom };
        let row_count = (((bottom - y - 351.) / 52.) as usize).clamp(1, 5);
        let folded = self.local.prefs.folded;
        let body = if folded {
            0.
        } else if notes.is_empty() {
            (h - 499.).clamp(49., 102.)
        } else {
            row_count.min(notes.len().max(2)) as f32 * 52.
        };
        arrow(
            ui,
            R(x - 8., y + 12., 28., 30.),
            A::Fold,
            !folded,
            true,
            true,
        );
        left(ui, R(x + 20., y, 118., 54.), "指示ボックス", 15., p.text);
        if w > 275. {
            left(
                ui,
                R(x + 132., y, 48., 54.),
                &format!("{:02}", notes.len()),
                13.,
                p.subtle,
            );
        }
        button(
            ui,
            R(x + w - 83., y + 11., 83., 32.),
            A::NewNote,
            Role::Button,
            "＋ 新規",
            allowed,
        );
        if !folded {
            if notes.is_empty() {
                let b = R(x, y + 54., w, body);
                ui.panel(b, p.surface, ui.theme.radius);
                let text = if self.frame.is_none() {
                    "最初に3D上で位置を指定します"
                } else {
                    "指示を保存するとここに並びます"
                };
                center(
                    ui,
                    R(
                        x,
                        b.center()[1] - if body > 73. { 24. } else { 12. },
                        w,
                        24.,
                    ),
                    text,
                    13.,
                    p.muted,
                );
                if body > 73. {
                    center(
                        ui,
                        R(x, b.center()[1] + 1., w, 24.),
                        "ピン・経路・ブラシで注釈を追加",
                        12.,
                        p.subtle,
                    );
                }
            }
            let more = notes.len() > row_count;
            let side = if more { 26. } else { 0. };
            let row_w = w - side;
            for (n, (id, note)) in notes
                .iter()
                .enumerate()
                .skip(self.notes_start)
                .take(row_count)
            {
                let cy = y + 54. + (n - self.notes_start) as f32 * 52.;
                let fg = ui.control(
                    R(x, cy, row_w, 48.),
                    Button::new(A::Note(n), Role::Row).selected(self.selection.keys.contains(id)),
                );
                left(
                    ui,
                    R(x + 10., cy + 2., row_w - 96., 20.),
                    &format!("{}   /   {}", id, note.note.frame),
                    11.,
                    fg,
                );
                let (label, tint) = decision(ui, note.decision);
                right(ui, R(x + row_w - 85., cy + 2., 75., 20.), label, 11., tint);
                left(
                    ui,
                    R(x + 10., cy + 20., row_w - 20., 24.),
                    note.note.text.lines().next().unwrap_or_default(),
                    13.,
                    p.text,
                );
            }
            if more {
                arrow(
                    ui,
                    R(x + w - 23., y + 54., 24., 23.),
                    A::Up,
                    true,
                    false,
                    self.notes_start > 0,
                );
                arrow(
                    ui,
                    R(x + w - 23., y + 54. + body - 26., 24., 23.),
                    A::Down,
                    true,
                    true,
                    self.notes_start + row_count < notes.len(),
                );
            }
        }
        let mid = y + 64. + body;
        ui.fill(R(x, mid, w, 1.), p.line);
        left(ui, R(x, mid + 9., 95., 26.), "対象", 14., p.text);
        let hint = if self.draft.note.frame.is_empty() {
            "撮影前".into()
        } else {
            format!(
                "{}   ·   注釈 {} 件",
                self.draft.note.frame,
                self.draft.note.strokes.len()
            )
        };
        right(ui, R(x + 96., mid + 9., w - 96., 26.), &hint, 12., p.muted);
        let tw = (w - 6.) / 5.;
        ui.panel(R(x, mid + 42., w, 36.), p.canvas, ui.theme.radius);
        for (i, (m, label)) in [
            (Mode::Auto, "自動"),
            (Mode::Terrain, "地形"),
            (Mode::Manual, "手置き"),
            (Mode::Generated, "生成物"),
            (Mode::Image, "画像"),
        ]
        .into_iter()
        .enumerate()
        {
            tab(
                ui,
                R(x + 3. + i as f32 * tw, mid + 45., tw, 30.),
                A::Mode(m),
                label,
                self.draft.note.mode == m,
                allowed && (self.frame.is_some() || m == Mode::Auto),
            );
        }
        let (target, color) = if let Some(t) = &self.target {
            let name = match &t.subject {
                Subject::Image { .. } => "画像上の位置".into(),
                Subject::Terrain { center, .. } => {
                    let biome = t.landscape.as_ref().map_or("地形", |p| p.biome.as_str());
                    let subject = t.route.as_deref().unwrap_or(biome);
                    format!("{subject}   X {:.1}   Z {:.1}", center[0], center[2])
                }
                Subject::Manual { placement } => format!("{}  ·  {}", placement.kind, placement.id),
                Subject::Generated { instance } => format!(
                    "{}  ·  {}  {}",
                    instance.rule,
                    instance.id,
                    if instance.pinned { "固定" } else { "" }
                ),
            };
            if t.uncertain {
                (format!("要確認  ·  {name}"), p.warning)
            } else {
                (name, p.accent)
            }
        } else if let Some(id) = &self.draft.note.placement {
            (id.clone(), p.muted)
        } else {
            ("位置を指定すると対象を表示します".into(), p.subtle)
        };
        left(ui, R(x, mid + 82., w, 25.), &target, 12., color);
        let title = key.map_or_else(|| "修正指示".into(), |k| format!("修正指示    {k}"));
        left(ui, R(x, mid + 116., 138., 28.), &title, 14., p.text);
        let state = if self.conflict {
            "外部更新あり"
        } else if self.dirty {
            "ローカル下書き"
        } else if key.is_some() {
            "保存済み"
        } else {
            "新規"
        };
        right(
            ui,
            R(x + 138., mid + 116., w - 138., 28.),
            state,
            12.,
            if self.conflict { p.warning } else { p.muted },
        );
        let text = R(x, mid + 150., w, bottom - 65. - (mid + 150.));
        button(
            ui,
            R(x, bottom - 52., 72., 36.),
            A::Discard,
            Role::Ghost,
            "破棄",
            self.dirty,
        );
        button(
            ui,
            R(x + 79., bottom - 52., w - 79., 36.),
            A::Save,
            Role::Primary,
            if self.conflict {
                "競合を確認"
            } else if key.is_some() {
                "指示を更新"
            } else {
                "指示を保存"
            },
            can_save,
        );
        if let Some(i) = item {
            let title = proposal.map_or("Codex からの提案待ち", |a| a.summary.as_str());
            let title = if self.selection.keys.len() > 1 {
                &format!("{} 件を選択中", self.selection.keys.len())
            } else {
                title
            };
            let fg = ui.control(
                R(x, bottom, w, 32.),
                Button::new(A::Acknowledge, Role::Ghost),
            );
            left(ui, R(x, bottom, w - 54., 32.), title, 13., fg);
            right(ui, R(x + w - 46., bottom, 46., 32.), "詳細", 12., p.info);
            let cell = (w - 15.) / 4.;
            for (n, (a, label)) in [
                (Decision::Accepted, "採用"),
                (Decision::Pending, "保留"),
                (Decision::Rejected, "却下"),
                (Decision::Rework, "再修正"),
            ]
            .into_iter()
            .enumerate()
            {
                ui.button(
                    R(x + n as f32 * (cell + 5.), bottom + 39., cell, 32.),
                    Button::new(A::Decide(a), Role::Button)
                        .enabled(can_decide)
                        .selected(i.decision == a),
                    label,
                );
            }
        }
        let sy = r.max[1] - 68.;
        ui.fill(R(x, sy, w, 1.), p.line);
        let accepted = notes
            .values()
            .filter(|i| i.decision == Decision::Accepted)
            .count();
        let label = if accepted > 0 {
            format!("採用 {} 件を確認", accepted)
        } else {
            "採用分を確認".into()
        };
        button(
            ui,
            R(x, sy + 15., w - 106., 37.),
            A::Preview,
            Role::Button,
            &label,
            allowed && accepted > 0,
        );
        button(
            ui,
            R(x + w - 98., sy + 15., 98., 37.),
            A::Publish,
            Role::Primary,
            "一括確定",
            can_publish,
        );
        self.field(text, false, "どこを、どう変えたいですか？");
    }
    pub(super) fn field(&mut self, r: Rect, dialog: bool, placeholder: &str) {
        let focus = self.focused && (dialog || self.modal.is_none());
        let editor = if dialog {
            &self.dialog_editor
        } else {
            &self.editor
        };
        let active = dialog || self.modal.is_none();
        let can_edit = dialog || self.writable();
        let ui = &mut self.ui;
        let p = ui.theme.colors;
        if active {
            ui.control(r, Button::new(A::Edit, Role::Field).enabled(can_edit));
        } else {
            ui.panel(r, p.canvas, ui.theme.radius);
        }
        if focus {
            ui.border(r, p.accent, ui.theme.radius, 1.4);
        }
        let clip = r.inset(11.);
        let Some(l) = ui.editor_layout(editor, 14., clip.size()[0] - 1.) else {
            return;
        };
        let prior = ui.clip;
        ui.clip = clip;
        let scroll = if dialog {
            &mut self.dialog_scroll
        } else {
            &mut self.scroll
        };
        scroll.resize(clip.size()[1], l.size()[1]);
        if focus
            && self.follow_caret
            && let Some(c) = l.caret()
        {
            scroll.reveal(c.min[1], c.max[1]);
        }
        let origin = [clip.min[0], clip.min[1] - scroll.offset()];
        let translate = |a: Rect| {
            R(
                a.min[0] + origin[0],
                a.min[1] + origin[1],
                a.size()[0],
                a.size()[1],
            )
        };
        if editor.text().is_empty() && !editor.composing() {
            left(
                ui,
                R(origin[0], origin[1], clip.size()[0], 22.),
                placeholder,
                13.,
                p.subtle,
            );
        }
        if focus {
            for &selection in l.selection() {
                ui.fill(translate(selection), mix(p.selected, p.accent, 0.24));
            }
        }
        ui.text(origin, clip, l.clone(), p.text);
        if focus && let Some(c) = l.caret() {
            let r = translate(c);
            ui.fill(R(r.min[0], r.min[1] + 2., 1.5, r.size()[1] - 4.), p.accent);
        }
        ui.clip = prior;
        if let Some(thumb) = scroll.thumb(R(r.max[0] - 7., clip.min[1], 3., clip.size()[1])) {
            ui.panel(thumb, p.subtle, 1.5);
        }
        if active {
            self.field = Some((l, origin, clip));
        }
    }
}
