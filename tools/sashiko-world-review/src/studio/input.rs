use super::{Action, Desk, Drag, Mark, Modal, Tool, View};
use crate::{Result, invalid};
use sashiko_ui::{editor::TextEditor, widgets::Input};

#[derive(Clone, Copy, Default, Debug)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pointer {
    Left,
    Middle,
    Right,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    A,
    C,
    D,
    E,
    Q,
    S,
    T,
    W,
    X,
    Y,
    Z,
    Shift,
    Home,
    End,
    Left,
    Right,
    Up,
    Down,
    Enter,
    Tab,
    Escape,
    Delete,
    Backspace,
    Space,
}
#[derive(Clone, Debug)]
pub enum Event {
    Move([f32; 2]),
    Button(Pointer, bool, Modifiers),
    Wheel(f32),
    Key(Key, bool, Modifiers),
    Text(String),
    Compose(String, Option<(usize, usize)>),
    Blur,
}
impl Desk {
    pub(super) fn can_fly(&self) -> bool {
        self.view == View::Live && !self.busy() && !self.focused && self.modal.is_none()
    }
    fn input_editor(&mut self) -> &mut TextEditor {
        if self.modal.is_some() {
            &mut self.dialog_editor
        } else {
            &mut self.editor
        }
    }
    fn place(&mut self, point: [f32; 2], extend: bool) {
        if let Some((l, o, _)) = &self.field
            && let Some(i) = l.hit([point[0] - o[0], point[1] - o[1]])
        {
            self.follow_caret = true;
            self.input_editor().place(i, extend);
        }
    }
    fn editor_change(&mut self) {
        self.follow_caret = true;
        if self.modal.is_none() && self.editor.text() != self.draft.note.text {
            self.editor.text().clone_into(&mut self.draft.note.text);
            self.edited();
        }
        self.changed = true;
    }
    fn insert_text(&mut self, text: &str) -> Result<()> {
        let editor = self.input_editor();
        if editor.text().len() - editor.selected().len() + text.len() > 65_536 {
            return Err(invalid("入力は 64 KiB 以内にしてください。"));
        }
        editor.insert(text);
        Ok(())
    }
    fn key(&mut self, key: Key, down: bool, mods: Modifiers) -> Result<()> {
        use Key::*;
        let axis = [A, D, Q, E, S, W, Shift].iter().position(|k| *k == key);
        if !down {
            if let Some(i) = axis {
                self.axes[i] = false;
            }
            return Ok(());
        }
        if self.busy() {
            return Ok(());
        }
        if self.focused {
            if self.input_editor().composing() {
                return Ok(());
            }
            match key {
                Escape => self.focused = false,
                Enter if mods.ctrl || self.modal == Some(Modal::New) => {
                    return self.action(
                        if self.modal.is_some() {
                            Action::Confirm
                        } else {
                            Action::Save
                        },
                        mods,
                    );
                }
                Enter => self.insert_text("\n")?,
                Backspace | Delete => self.input_editor().delete(key == Delete),
                Left | Right => self.input_editor().move_grapheme(key == Right, mods.shift),
                Up | Down | Home | End => {
                    if let Some(caret) = self.field_cursor() {
                        let [mut x, mut y] = caret.center();
                        match key {
                            Up => y -= caret.size()[1],
                            Down => y += caret.size()[1],
                            Home => x = -10000.,
                            _ => x = 10000.,
                        }
                        self.place([x, y], mods.shift);
                    }
                }
                A if mods.ctrl => self.input_editor().select_all(),
                C | X if mods.ctrl => {
                    let s = self.input_editor().selected().to_owned();
                    if !s.is_empty() {
                        self.clipboard = Some(s);
                        if key == X {
                            self.input_editor().insert("");
                        }
                    }
                }
                Tab => {
                    self.focused = false;
                    self.focus_next(mods.shift);
                }
                _ => {}
            }
            self.editor_change();
            return Ok(());
        }
        if key == Escape {
            if self.modal.is_some() {
                self.close_modal();
            } else if self.drag.is_some() {
                self.cancel();
            } else if self.live_pair {
                self.action(Action::Display(View::Live), mods)?;
            } else if self.view.paired() {
                self.action(Action::Display(View::Still), mods)?;
            }
            return Ok(());
        }
        if key == Tab {
            if self.live_pair && self.modal.is_none() {
                self.action(Action::Switch, mods)?;
            } else {
                self.focus_next(mods.shift);
            }
            return Ok(());
        }
        if key == Enter && mods.ctrl && self.modal.is_none() {
            return self.action(Action::Save, mods);
        }
        if key == Enter || (key == Space && self.modal.is_some()) {
            if let Some(a) = self.ui.input(Input::Activate).action {
                self.action(a, mods)?;
            }
            return Ok(());
        }
        if self.modal.is_some() {
            return Ok(());
        }
        if mods.ctrl {
            match key {
                Z if !mods.shift => self.action(Action::Undo, mods)?,
                Z | Y => self.action(Action::Redo, mods)?,
                _ => {}
            }
        } else if self.can_fly() {
            if let Some(i) = axis {
                self.axes[i] = true;
            }
            match key {
                T => self.action(Action::Terrain, mods)?,
                Home => self.action(Action::Home, mods)?,
                Space if !self.live_pair => self.capture()?,
                _ => {}
            }
        }
        Ok(())
    }
    fn focus_next(&mut self, prev: bool) {
        self.ui.input(if prev {
            Input::FocusPrevious
        } else {
            Input::FocusNext
        });
        self.focused = self.ui.focus() == Some(Action::Edit);
        self.axes.fill(false);
        self.changed = true;
    }
    fn press(&mut self, button: Pointer, mods: Modifiers) -> Result<()> {
        if self.busy() || self.drag.is_some() {
            return Ok(());
        }
        let p = self.cursor;
        let hit = self.ui.action_at(p);
        self.changed = true;
        if self.focused && hit != Some(Action::Edit) {
            self.input_editor().set_preedit("");
            self.focused = false;
        }
        if button != Pointer::Left {
            if hit == Some(Action::Canvas) {
                self.drag = match (button, self.view) {
                    (Pointer::Right, View::Live) => Some(Drag::Look),
                    (Pointer::Middle | Pointer::Right, _) if self.view != View::Live => {
                        Some(Drag::Pan)
                    }
                    _ => None,
                };
            }
            return Ok(());
        }
        self.ui.input(Input::Press(p));
        self.drag = match hit {
            Some(Action::Left) => Some(Drag::Left),
            Some(Action::Right) => Some(Drag::Right),
            Some(Action::Divider) => Some(Drag::Split),
            Some(Action::Edit) => {
                self.axes.fill(false);
                self.focused = true;
                self.place(p, mods.shift);
                Some(Drag::Text)
            }
            Some(Action::Canvas) if self.view == View::Split => Some(Drag::Split),
            Some(Action::Canvas) if self.writable() && !self.live_pair && !self.view.paired() => {
                let Some(point) = self.canvas.pixel(p) else {
                    return Ok(());
                };
                if self.view == View::Live {
                    if self.tool == Tool::Erase {
                        return Ok(());
                    }
                    self.capture()?;
                }
                self.released = false;
                self.gesture = Some(Mark {
                    tool: self.tool,
                    points: vec![point],
                    radius: self.radius,
                });
                Some(Drag::Stroke)
            }
            _ => None,
        };
        if self.drag == Some(Drag::Split) {
            self.drag_split();
        }
        Ok(())
    }
    fn release(&mut self, button: Pointer, mods: Modifiers) -> Result<()> {
        let d = self.drag;
        if !matches!(
            (d, button),
            (Some(Drag::Look), Pointer::Right)
                | (Some(Drag::Pan), Pointer::Right | Pointer::Middle)
        ) && (button != Pointer::Left || matches!(d, Some(Drag::Look | Drag::Pan)))
        {
            return Ok(());
        }
        self.changed = true;
        self.drag = None;
        if button != Pointer::Left {
            return Ok(());
        }
        let a = self.ui.input(Input::Release(self.cursor)).action;
        match d {
            Some(Drag::Stroke) => self.commit_stroke()?,
            Some(Drag::Left | Drag::Right) => self.local.save_layout()?,
            None if let Some(a) = a => self.action(a, mods)?,
            _ => {}
        }
        Ok(())
    }
    fn drag_split(&mut self) {
        let r = self.canvas.bounds();
        self.split = ((self.cursor[0] - r.min[0]) / r.size()[0]).clamp(0., 1.);
    }
    fn moved(&mut self, p: [f32; 2]) {
        let [dx, dy] = [p[0] - self.cursor[0], p[1] - self.cursor[1]];
        self.changed |= self.ui.action_at(p) != self.ui.action_at(self.cursor)
            || self.drag.is_some()
            || self.view == View::Still
                && self
                    .frame
                    .as_ref()
                    .is_some_and(|f| f.info.viewpoint.overhead)
                && self.canvas.pixel(p) != self.canvas.pixel(self.cursor);
        self.cursor = p;
        self.ui.input(Input::Move(p));
        match self.drag {
            Some(Drag::Left) => self.local.prefs.left = p[0].clamp(138., 364.),
            Some(Drag::Right) => {
                self.local.prefs.right = (self.ui.size[0] - p[0]).clamp(300., 540.)
            }
            Some(Drag::Pan) => self.canvas.pan_by([dx, dy]),
            Some(Drag::Look) if self.can_fly() => self.pose.fly([0.; 3], [dx * 0.003, -dy * 0.003]),
            Some(Drag::Split) => self.drag_split(),
            Some(Drag::Stroke) => {
                if let (Some(stroke), Some(point)) = (&mut self.gesture, self.canvas.pixel(p))
                    && stroke.tool != Tool::Pin
                    && stroke.points.last() != Some(&point)
                {
                    stroke.points.push(point);
                }
            }
            Some(Drag::Text) => self.place(p, true),
            _ => {}
        }
    }
    fn cancel(&mut self) {
        self.ui.input(Input::Cancel);
        self.axes.fill(false);
        self.drag = None;
        self.focused = false;
        self.input_editor().set_preedit("");
        self.gesture = None;
        self.released = false;
        self.changed = true;
    }
    fn wheel(&mut self, n: f32) -> Result<()> {
        if n == 0. || self.busy() || self.drag.is_some() {
            return Ok(());
        }
        let step = if n > 0. { -1 } else { 1 };
        let p = self.cursor;
        if self.modal.is_some() {
            self.dialog_scroll.by(-n * 44.);
            self.follow_caret = false;
            self.page(step)?;
        } else if self
            .field
            .as_ref()
            .is_some_and(|(_, _, clip)| clip.contains(p))
        {
            self.scroll.by(-n * 44.);
            self.follow_caret = false;
            self.changed = true;
        } else if self.canvas.area.contains(p) {
            if self.view != View::Live {
                self.canvas.zoom_at(p, 1.18f32.powf(n));
                self.changed = true;
            } else if self.can_fly() {
                self.pose.fov_y = (self.pose.fov_y - n * 2.).clamp(15., 110.);
            }
        } else if p[0] < self.canvas.area.min[0] {
            self.page(step)?;
        } else if p[0] > self.canvas.area.max[0] {
            self.notes_page(step);
        }
        Ok(())
    }
    pub fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Move(p) => self.moved(p),
            Event::Button(b, true, m) => self.press(b, m)?,
            Event::Button(b, false, m) => self.release(b, m)?,
            Event::Wheel(n) => self.wheel(n)?,
            Event::Key(k, down, m) => self.key(k, down, m)?,
            Event::Compose(v, r) if self.focused => {
                self.follow_caret = true;
                self.input_editor().compose(&v, r);
                self.changed = true;
            }
            Event::Text(text) if self.focused => {
                if text.contains('\r') {
                    self.insert_text(&text.replace("\r\n", "\n").replace('\r', "\n"))?;
                } else {
                    self.insert_text(&text)?;
                }
                self.editor_change();
            }
            Event::Blur => {
                self.cancel();
                self.flush()?;
            }
            _ => {}
        }
        Ok(())
    }
}
