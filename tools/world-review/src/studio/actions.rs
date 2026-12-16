use super::{Action, Desk, Draft, Modal, Modifiers, Scope, View, local};
use crate::{Decision, Mode, Result, Review, invalid};
use sashiko_ui::{editor::TextEditor, widgets::Input};

impl Desk {
    pub(super) fn open_modal(&mut self, modal: Modal) {
        self.editor.set_preedit("");
        self.axes.fill(false);
        self.dialog_editor = TextEditor::default();
        self.dialog_scroll = Default::default();
        self.follow_caret = true;
        self.focused = matches!(modal, Modal::New | Modal::Rework);
        self.modal = Some(modal);
        self.dialog_page = 0;
        self.drag = None;
        self.ui.input(Input::Cancel);
        self.changed = true;
    }
    pub(super) fn close_modal(&mut self) {
        self.modal = None;
        self.sections = None;
        self.focused = false;
        self.dialog_scroll = Default::default();
        self.follow_caret = true;
        self.changed = true;
    }
    fn switch_case(&mut self, review: Review) -> Result<()> {
        if review.path() == self.review.path() {
            self.close_modal();
            return Ok(());
        }
        self.flush()?;
        let mut other = Self::from_review(review, self.backend.clone())?;
        other.cursor = self.cursor;
        *self = other;
        Ok(())
    }
    fn show_frame(&mut self, n: usize) -> Result<()> {
        let key = self
            .review
            .data
            .frames
            .keys()
            .nth(n)
            .cloned()
            .ok_or_else(|| invalid("視点を選択してください。"))?;
        self.selection.keys.clear();
        self.activate(&key, None)
    }
    fn show_note(&mut self, n: usize, mods: Modifiers) -> Result<()> {
        let notes = &self.review.data.instructions;
        let (key, item) = notes
            .iter()
            .nth(n)
            .ok_or_else(|| invalid("指示を選択してください。"))?;
        self.selection
            .select(key.clone(), notes.keys().cloned(), mods.ctrl, mods.shift);
        let edit = if self.selection.keys.contains(key) {
            Some(key)
        } else {
            self.selection.keys.last()
        };
        let frame = edit.map_or_else(|| item.note.frame.clone(), |k| notes[k].note.frame.clone());
        self.activate(&frame, edit.cloned().as_deref())?;
        self.frames_start = self
            .review
            .data
            .frames
            .keys()
            .position(|k| *k == frame)
            .unwrap_or_default()
            .saturating_sub(1);
        self.thumbnails()
    }
    fn set_mode(&mut self, mode: Mode) -> Result<()> {
        if mode == Mode::Generated {
            let mut ids = self
                .target
                .as_ref()
                .map(|t| t.generated_candidates.clone())
                .unwrap_or_default();
            if let Some(frame) = &self.frame {
                let known: std::collections::BTreeSet<_> = ids.iter().cloned().collect();
                ids.extend(
                    frame
                        .visible_generated()
                        .filter(|g| !known.contains(&g.id))
                        .map(|g| g.id.clone()),
                );
            }
            if ids.is_empty() {
                return Err(invalid(
                    "選択できる生成物がありません。草花は地形の範囲で指定してください。",
                ));
            }
            self.choices = ids;
            self.open_modal(Modal::Generated);
        } else if mode == Mode::Manual {
            let mut ids = Vec::new();
            if let Some(t) = &self.target {
                ids.clone_from(&t.manual_candidates);
            }
            if let Some(f) = &self.frame {
                for p in f.visible() {
                    if !ids.contains(&p.id) {
                        ids.push(p.id.clone());
                    }
                }
            }
            if ids.is_empty() {
                return Err(invalid("この視点には選択できる手動配置がありません。"));
            }
            self.choices = ids;
            self.open_modal(Modal::Placement);
        } else if self.draft.note.mode != mode {
            self.draft.note.mode = mode;
            self.draft.note.placement = None;
            self.edited();
            self.reselect();
        }
        Ok(())
    }
    pub(super) fn can_save(&self) -> bool {
        self.conflict
            || (self.writable()
                && self.dirty
                && !self.editor.composing()
                && !self.editor.text().trim().is_empty()
                && self.target.is_some())
    }
    pub(super) fn can_publish(&self) -> bool {
        self.writable()
            && self.scope == Scope::Preview
            && (self.view.paired() || self.live_pair)
            && self.prepared_preview.is_some()
    }
    fn save_note(&mut self, copy: bool) -> Result<()> {
        if self.conflict && !copy {
            self.open_modal(Modal::Conflict);
            return Ok(());
        }
        if self.editor.composing() {
            return Err(invalid("入力を確定してください。"));
        }
        self.flush()?;
        let key = self.review.annotate(
            self.review.data.revision,
            self.draft.note.clone(),
            if copy {
                None
            } else {
                self.draft.edit.as_deref()
            },
        )?;
        self.local.remember(&self.draft, false)?;
        self.dirty = false;
        self.conflict = false;
        self.draft = Draft::load(&self.review, &self.draft.note.frame, Some(&key))?;
        // The inbox trims surrounding whitespace. Keep the editor on the
        // committed text so merely moving the caret cannot dirty the note.
        if self.editor.text() != self.draft.note.text {
            self.editor.select_all();
            self.editor.insert(&self.draft.note.text);
        }
        self.selection.keys.clear();
        self.selection.keys.insert(key.clone());
        self.reset_comparison();
        self.follow_selection();
        self.thumbnails()?;
        self.status = format!("{key}  を指示ボックスに保存しました");
        self.save_soon();
        self.close_modal();
        Ok(())
    }
    fn discard(&mut self) -> Result<()> {
        self.local.remember(&self.draft, false)?;
        self.pending_save = None;
        let key = self
            .draft
            .edit
            .clone()
            .filter(|k| self.review.data.instructions.contains_key(k));
        let frame = key.as_ref().map_or_else(
            || self.draft.note.frame.clone(),
            |k| self.review.data.instructions[k].note.frame.clone(),
        );
        self.close_modal();
        self.activate(&frame, key.as_deref())
    }
    pub(super) fn reset_comparison(&mut self) {
        self.prepared_preview = None;
        self.scope = Scope::Candidate;
        self.live_pair = false;
        self.after = false;
        if self.view.paired() {
            self.view = View::Still;
        }
        self.clear_pair();
    }
    pub(super) fn set_still(&mut self) {
        self.axes.fill(false);
        self.live_pair = false;
        self.after = false;
        self.view = View::Still;
        if let Some(frame) = &self.frame {
            self.pose.overhead = frame.info.viewpoint.overhead;
            self.pose.layer = frame.info.viewpoint.layer;
            self.canvas.pixels = frame.image.size;
        }
    }
    pub(super) fn can_decide(&self) -> bool {
        self.writable()
            && !self.dirty
            && !self.selection.keys.is_empty()
            && self.selection.keys.iter().all(|k| {
                self.review
                    .data
                    .instructions
                    .get(k)
                    .is_some_and(|i| i.proposal.is_some() && i.decision != Decision::Rework)
            })
    }
    fn decide(&mut self, decision: Decision) -> Result<()> {
        if !self.can_decide() {
            return Err(invalid("修正案のある保存済み指示を選択してください。"));
        }
        let changes: Vec<_> = self
            .selection
            .keys
            .iter()
            .map(|k| (k.clone(), decision, self.dialog_editor.text().to_owned()))
            .collect();
        self.review.decide(self.review.data.revision, &changes)?;
        self.draft = Draft::load(
            &self.review,
            &self.draft.note.frame,
            self.draft.edit.as_deref(),
        )?;
        self.reset_comparison();
        self.status = format!("{} 件の判断を保存しました", changes.len());
        self.close_modal();
        Ok(())
    }
    fn confirm(&mut self) -> Result<()> {
        match self.modal {
            Some(Modal::New) => {
                let review = Review::create(
                    &self.review.project,
                    &self.review.data.assets,
                    &self.local.inbox,
                    self.dialog_editor.text(),
                )?;
                self.switch_case(review)?;
            }
            Some(Modal::Confirm) => {
                let token = self
                    .prepared_preview
                    .ok_or_else(|| invalid("採用分を再確認してください。"))?;
                self.review.finalize(self.review.data.revision, token)?;
                self.prepared_preview = None;
                self.close_modal();
                self.status = "一括確定しました。次回のゲーム起動時に反映されます".into();
            }
            Some(Modal::Rework) => self.decide(Decision::Rework)?,
            Some(Modal::Replace) => self.save_note(false)?,
            Some(Modal::Discard | Modal::Conflict) => self.discard()?,
            _ => self.close_modal(),
        }
        Ok(())
    }
    pub(super) fn page(&mut self, delta: isize) -> Result<()> {
        if let Some(modal) = self.modal {
            let count = match modal {
                Modal::Cases => self.cases.len(),
                Modal::Placement | Modal::Generated => self.choices.len(),
                Modal::Layers => self.survey.as_ref().map_or(0, |s| s.layers.len()),
                _ => 0,
            };
            self.dialog_page = self
                .dialog_page
                .saturating_add_signed(delta)
                .min(count.saturating_sub(1) / 7);
        } else {
            self.frames_start = self
                .frames_start
                .saturating_add_signed(delta)
                .min(self.review.data.frames.len().saturating_sub(1));
            self.thumbnails()?;
        }
        self.changed = true;
        Ok(())
    }
    pub(super) fn notes_page(&mut self, delta: isize) {
        self.notes_start = self
            .notes_start
            .saturating_add_signed(delta)
            .min(self.review.data.instructions.len().saturating_sub(1));
        self.changed = true;
    }
    pub fn action(&mut self, a: Action, mods: Modifiers) -> Result<()> {
        use Action::*;
        if self.busy() || (a == Save && !self.can_save()) {
            return Ok(());
        }
        self.changed = true;
        self.axes.fill(false);
        self.focused = a == Edit;
        let before = self.pose;
        match a {
            Settings => self.open_modal(Modal::Settings),
            Help => self.open_modal(Modal::Help),
            Cases => {
                self.cases = local::cases(
                    &self.review.project,
                    &self.local.inbox,
                    &self.review.data.assets,
                )?;
                self.open_modal(Modal::Cases);
            }
            Case(n) => {
                let r = self
                    .cases
                    .get(n)
                    .ok_or_else(|| invalid("unknown review"))?
                    .reload()?;
                self.switch_case(r)?;
            }
            NewCase => self.open_modal(Modal::New),
            Frame(n) => self.show_frame(n)?,
            Note(n) => self.show_note(n, mods)?,
            NewNote => {
                self.selection.keys.clear();
                self.activate(&self.draft.note.frame.clone(), None)?;
            }
            Navigator | Fold | Theme(_) | Shape | Reset => {
                let p = &mut self.local.prefs;
                match a {
                    Navigator => p.collapsed = !p.collapsed,
                    Fold => p.folded = !p.folded,
                    Theme(n) => p.theme = n,
                    Shape => p.square = !p.square,
                    _ => *p = local::Preferences::default(),
                }
                self.local.save_layout()?;
            }
            Previous => self.page(-1)?,
            Next => self.page(1)?,
            Up => self.notes_page(-1),
            Down => self.notes_page(1),
            Display(View::Live) | LivePair => {
                self.live_pair = a == LivePair;
                if self.live_pair {
                    self.review.chosen(self.scope)?;
                    if let Some(f) = &self.frame {
                        self.pose = f.info.viewpoint;
                    }
                }
                self.after = self.live_pair;
                self.pose.overhead = false;
                self.view = View::Live;
                self.canvas.pixels = self.pose.extent;
                self.canvas.fit();
            }
            Display(View::Still) if self.frame.is_some() => self.set_still(),
            Display(v) if self.view.paired() && v.paired() => self.view = v,
            Compare => self.compare(self.scope, false)?,
            CompareScope(scope) if scope != self.scope && self.live_pair => {
                self.review.chosen(scope)?;
                self.scope = scope;
            }
            CompareScope(scope) if scope != self.scope && self.view.paired() => {
                self.compare(scope, false)?;
            }
            ToggleMarks if self.view.paired() => self.compare_marks = !self.compare_marks,
            ToggleMarks if self.view == View::Still => self.show_marks = !self.show_marks,
            Switch if self.live_pair => self.after = !self.after,
            Side(after) if self.live_pair => self.after = after,
            Terrain => self.pose.terrain_only = !self.pose.terrain_only,
            Overview if self.view == View::Still && self.pose.overhead => self.canvas.fit(),
            Overview => self.overview()?,
            Jump => self.jump()?,
            Layers if self.survey.is_some() => self.open_modal(Modal::Layers),
            Layer(layer) => self.choose_layer(layer)?,
            Sections => self.open_section(0, None)?,
            SectionMove(n) if self.modal == Some(Modal::Sections) => self.open_section(n, None)?,
            SectionAt(at) if self.modal == Some(Modal::Sections) => self.open_section(0, at)?,
            Home => {
                self.pose = self
                    .frame
                    .as_ref()
                    .map_or(self.review.project.viewpoint, |f| f.info.viewpoint);
                self.pose.overhead = false;
            }
            Capture => self.capture()?,
            Tool(tool) => self.tool = tool,
            Smaller => self.radius = self.radius.saturating_sub(4).max(2),
            Larger => self.radius = (self.radius + 4).min(128),
            Undo | Redo => {
                let strokes = &mut self.draft.note.strokes;
                let (src, dst) = if a == Undo {
                    (strokes, &mut self.redo)
                } else {
                    (&mut self.redo, strokes)
                };
                if let Some(mark) = src.pop() {
                    dst.push(mark);
                    self.edited();
                    self.reselect();
                }
            }
            Fit => self.canvas.fit(),
            ZoomIn | ZoomOut => self.canvas.zoom_at(
                self.canvas.area.center(),
                if a == ZoomIn { 1.25 } else { 0.8 },
            ),
            Mode(m) => self.set_mode(m)?,
            Placement(n) => {
                let mode = if self.modal == Some(Modal::Generated) {
                    crate::Mode::Generated
                } else {
                    crate::Mode::Manual
                };
                let id = self
                    .choices
                    .get(n)
                    .ok_or_else(|| invalid("unknown placement"))?
                    .clone();
                if self.draft.note.placement.as_ref() != Some(&id) || self.draft.note.mode != mode {
                    self.draft.note.placement = Some(id);
                    self.draft.note.mode = mode;
                    self.edited();
                    self.reselect();
                }
                self.close_modal();
            }
            Save if self.conflict => self.open_modal(Modal::Conflict),
            Save if self
                .draft
                .edit
                .as_ref()
                .is_some_and(|k| self.review.data.instructions[k].proposal.is_some()) =>
            {
                self.open_modal(Modal::Replace)
            }
            Save => self.save_note(false)?,
            SaveCopy => self.save_note(true)?,
            Discard => self.open_modal(Modal::Discard),
            Prompt => {
                self.clipboard = Some(self.review.prompt(&std::env::current_exe()?));
                self.status = "保存済みの指示を参照する依頼文をコピーしました".into();
            }
            Decide(Decision::Rework) => self.open_modal(Modal::Rework),
            Decide(d) => self.decide(d)?,
            Preview => {
                self.review.preview(self.review.data.revision)?;
                self.prepared_preview = None;
                self.compare(Scope::Preview, true)?;
            }
            Publish if self.can_publish() => self.open_modal(Modal::Confirm),
            Close => self.close_modal(),
            Confirm => self.confirm()?,
            Acknowledge => self.open_modal(Modal::Details),
            _ => {}
        }
        self.camera_cut |= self.pose != before;
        Ok(())
    }
}
