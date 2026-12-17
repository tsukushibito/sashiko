use super::{Desk, Job, Scope, View};
use crate::{Image, Pair, Result, invalid};
use std::path::Path;

pub(super) const STILL: u64 = 1;
pub(super) const MASK: u64 = 2;
pub(super) const BEFORE: u64 = 3;
pub(super) const AFTER: u64 = 4;
pub(super) const DIFFERENCE: u64 = 5;
pub(super) const SHEET: u64 = 6;
pub(super) const ROWS: usize = 10;
const THUMB: [u32; 2] = [240, 135];

#[derive(Default)]
pub(super) struct Pictures {
    stamp: u64,
    slots: [Option<(u64, Image)>; SHEET as usize],
}
impl Pictures {
    fn put(&mut self, id: u64, image: Option<Image>) {
        self.stamp += 1;
        self.slots[id as usize - 1] = image.map(|i| (self.stamp, i));
    }
    pub fn iter(&self) -> impl Iterator<Item = (u64, u64, &Image)> {
        self.slots.iter().enumerate().filter_map(|(i, s)| {
            s.as_ref()
                .map(|(stamp, image)| (i as u64 + 1, *stamp, image))
        })
    }
}
impl Desk {
    pub(super) fn thumbnails(&mut self) -> Result<()> {
        let frames = &self.review.data.frames;
        if frames.is_empty() {
            self.pictures.put(SHEET, None);
            return Ok(());
        }
        self.frames_start = self.frames_start.min(frames.len() - 1);
        let [w, h] = THUMB;
        let mut sheet = Image {
            size: [w, h * ROWS as u32],
            rgba: vec![0; (w * h * 4) as usize * ROWS],
        };
        for (row, f) in frames
            .values()
            .skip(self.frames_start)
            .take(ROWS)
            .enumerate()
        {
            let image = Image::open(&self.review.folder.join(&f.image))?.thumbnail(w);
            let [tw, th] = image.size;
            let scale = (w as f32 / tw as f32).min(h as f32 / th as f32);
            let dw = (tw as f32 * scale).round().clamp(1., w as f32) as u32;
            let dh = (th as f32 * scale).round().clamp(1., h as f32) as u32;
            for y in 0..dh {
                let dst = (row as u32 * h + (h - dh) / 2 + y) * w + (w - dw) / 2;
                for x in 0..dw {
                    let dst = ((dst + x) * 4) as usize;
                    let src = ((y * th / dh * tw + x * tw / dw) * 4) as usize;
                    sheet.rgba[dst..dst + 4].copy_from_slice(&image.rgba[src..src + 4]);
                }
            }
        }
        self.pictures.put(SHEET, Some(sheet));
        Ok(())
    }
    pub(super) fn update_frame(&mut self) -> Result<()> {
        self.clear_pair();
        self.pictures
            .put(STILL, self.frame.as_ref().map(|f| f.image.clone()));
        self.reselect();
        self.thumbnails()
    }
    pub(super) fn reselect(&mut self) {
        self.changed = true;
        let result = self.frame.as_ref().and_then(|f| {
            if self.draft.note.strokes.is_empty() {
                return None;
            }
            match f.select(&self.draft.note, self.review.project.masked_kinds) {
                Ok(a) => Some(a),
                Err(e) => {
                    self.status = e.to_string();
                    None
                }
            }
        });
        self.target = None;
        self.pictures.put(
            MASK,
            result.map(|mut a| {
                if let Some(s) = &self.survey {
                    a.target.describe(&s.map, s.routes.as_deref());
                }
                self.target = Some(a.target);
                a.overlay
            }),
        );
    }
    pub(super) fn clear_pair(&mut self) {
        for id in [BEFORE, AFTER, DIFFERENCE] {
            self.pictures.put(id, None);
        }
    }
    fn show_pair(&mut self, pair: Pair) -> Result<()> {
        self.pictures
            .put(DIFFERENCE, Some(pair.before.difference(&pair.after)?));
        self.pictures.put(BEFORE, Some(pair.before));
        self.pictures.put(AFTER, Some(pair.after));
        self.view = View::Split;
        self.changed = true;
        Ok(())
    }
    pub(super) fn compare(&mut self, scope: Scope, all: bool) -> Result<()> {
        let mut frames = self.review.comparison_frames(scope)?;
        let current = &self.draft.note.frame;
        if !all && !current.is_empty() {
            frames = vec![current.clone()];
        }
        if frames.is_empty() {
            return Err(invalid("撮影済みの視点を選択してください。"));
        }
        if !frames.contains(current) {
            self.activate(&frames[0], None)?;
            self.selection.keys.clear();
        }
        let mut missing = Vec::new();
        let mut current_pair = None;
        for key in frames {
            if let Some(pair) = self.review.comparison(&key, scope)? {
                if key == self.draft.note.frame {
                    current_pair = Some(pair);
                }
            } else if self.review.data.frames[&key].viewpoint.overhead {
                let pair = self.review.compare_overview(&key, scope)?;
                if key == self.draft.note.frame {
                    current_pair = Some(pair);
                }
            } else {
                if !self.review.data.frames[&key]
                    .backend
                    .eq_ignore_ascii_case(&self.backend)
                {
                    return Err(invalid(format!(
                        "撮影時と同じ {} で起動してください。",
                        self.review.data.frames[&key].backend
                    )));
                }
                missing.push((Job::Pair(scope), key));
            }
        }
        self.set_still();
        self.scope = scope;
        self.clear_pair();
        if let Some(pair) = current_pair {
            self.show_pair(pair)?;
        }
        self.jobs.extend(missing);
        if all && self.jobs.is_empty() {
            self.reviewed()?;
        }
        self.changed = true;
        Ok(())
    }
    fn reviewed(&mut self) -> Result<()> {
        self.prepared_preview = self.review.chosen(Scope::Preview)?.token;
        self.status = "採用分のプレビューを確認してから一括確定してください".into();
        Ok(())
    }
    pub(super) fn capture(&mut self) -> Result<()> {
        if !self.writable() || self.view != View::Live || self.live_pair || self.busy() {
            return Err(invalid("基準の3Dビューで撮影してください。"));
        }
        self.pose.validate().map_err(invalid)?;
        self.axes.fill(false);
        self.jobs.push_back((Job::Original, String::new()));
        self.changed = true;
        Ok(())
    }
    /// Host writes one numbered directory per scene (color + depth-derived
    /// selection + camera manifest), always before adding the Studio chrome.
    pub fn capture_index(&self) -> usize {
        usize::from(self.last_pair)
    }
    pub fn received(&mut self, dir: &Path) -> Result<()> {
        let (kind, key) = self
            .jobs
            .front()
            .cloned()
            .ok_or_else(|| invalid("no pending capture"))?;
        self.changed = true;
        if let Job::Original = kind {
            let key = self
                .review
                .capture(self.review.data.revision, &[dir.join("0000")])?;
            // Unmarked new text can precede any shot. Never move an edit
            // of a saved instruction or a gesture tied to earlier pixels.
            let carry = (self.dirty
                && self.draft.edit.is_none()
                && self.draft.note.strokes.is_empty()
                && !self.draft.note.text.is_empty())
            .then(|| (self.draft.slot(), self.draft.note.text.clone()));
            self.selection.keys.clear();
            self.reset_comparison();
            self.activate(&key, None)?;
            if let Some((previous, text)) = carry {
                self.editor.insert(&text);
                self.draft.note.text = text;
                self.edited();
                self.local.transfer(&previous, &self.draft)?;
                self.pending_save = None;
            }
            self.follow_selection();
            self.thumbnails()?;
            self.jobs.pop_front();
            self.status = format!("{key}  を保存しました");
            if self.released {
                self.commit_stroke()?;
            }
        } else if !self.last_pair {
            self.last_pair = true;
        } else if let Job::Pair(scope) = kind {
            let pair = self.review.store_comparison(&key, scope, dir, 0)?;
            self.last_pair = false;
            self.jobs.pop_front();
            if key == self.draft.note.frame {
                self.show_pair(pair)?;
            }
            if self.jobs.is_empty() && scope == Scope::Preview {
                self.reviewed()?;
            }
        }
        Ok(())
    }
    pub fn abort_capture(&mut self) {
        self.jobs.clear();
        self.last_pair = false;
        self.gesture = None;
        self.drag = None;
        self.released = false;
        self.changed = true;
    }
    pub(super) fn commit_stroke(&mut self) -> Result<()> {
        self.released = true;
        if self.busy() {
            return Ok(());
        }
        if let Some(s) = self.gesture.take() {
            if self.view != View::Still {
                return Err(invalid("撮影を完了できませんでした。"));
            }
            self.draft.note.strokes.push(s);
            self.show_marks = true;
            self.redo.clear();
            self.reselect();
            self.edited();
        }
        self.released = false;
        Ok(())
    }
}
