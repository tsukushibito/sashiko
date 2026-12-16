//! Focus, modal boundaries, pointer capture and action routing.
use super::{ControlKind, Node, Rect, Screen, ViewError, Widget};

#[derive(Clone, Copy)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy)]
pub enum Input {
    /// Cancel capture, then dismiss the active modal, otherwise bubble to the host.
    Back,
    Press([f32; 2]),
    Release([f32; 2]),
    Move([f32; 2]),
    Adjust(i32),
    Cancel,
    FocusNext,
    FocusPrevious,
    Navigate(Direction),
    Activate,
}

pub struct Response<A> {
    pub consumed: bool,
    pub action: Option<A>,
}

impl<A: Copy> Screen<A> {
    /// Index in the current view. Use [`Self::focus_path`] to bookmark a control.
    pub fn focused(&self) -> Option<usize> {
        self.focus
    }
    pub fn focused_action(&self) -> Option<A> {
        self.focused().and_then(|i| self.nodes[i].button())
    }
    pub fn pressed_action(&self) -> Option<A> {
        self.pressed.and_then(|i| self.nodes[i].button())
    }

    /// Bookmark a focus target across replacement of the whole view.
    pub fn focus_path(&self) -> Option<Vec<u64>> {
        let mut index = self.focused()?;
        let mut path = Vec::new();
        loop {
            let element = &self.nodes[index].element;
            path.push(element.key);
            let Some(parent) = element.parent else { break };
            index = parent;
        }
        path.reverse();
        Some(path)
    }

    pub fn restore_focus(&mut self, path: &[u64]) -> bool {
        let mut parent = None;
        let mut descendants = self.nodes.iter().enumerate();
        for key in path {
            let Some((index, _)) =
                descendants.find(|(_, n)| n.element.parent == parent && n.element.key == *key)
            else {
                return false;
            };
            parent = Some(index);
        }
        let Some(i) = parent.filter(|&i| self.in_modal(i) && self.nodes[i].button().is_some())
        else {
            return false;
        };
        self.focus = Some(i);
        self.paint_dirty = true;
        true
    }

    /// Apply a modal boundary before feeding the next queued event.
    pub fn set_modal(&mut self, root: Option<usize>) -> Result<(), ViewError> {
        if root.is_some_and(|i| i >= self.nodes.len()) {
            return Err(ViewError::InvalidParent);
        }
        if self.modal == root {
            return Ok(());
        }
        if self.modal.is_none() {
            self.return_focus = self.focus;
        }
        self.modal = root;
        self.reset_modal_focus();
        Ok(())
    }

    // Explicit transitions and removal during update use the same focus policy.
    pub(super) fn reset_modal_focus(&mut self) {
        self.paint_dirty = true;
        self.pressed = None;
        self.focus = if self.modal.is_none() {
            self.return_focus.take()
        } else {
            None
        };
        if self
            .focused()
            .is_none_or(|i| self.nodes[i].button().is_none())
        {
            self.focus = self
                .nodes
                .iter()
                .enumerate()
                .find(|(i, n)| self.in_modal(*i) && n.button().is_some())
                .map(|(i, _)| i);
        }
    }

    fn in_modal(&self, mut index: usize) -> bool {
        let Some(root) = self.modal else { return true };
        loop {
            let node = &self.nodes[index];
            if index == root {
                return true;
            }
            let Some(parent) = node.element.parent else {
                return false;
            };
            index = parent;
        }
    }

    fn hit(&self, point: [f32; 2]) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .rev()
            .find(|(i, n)| {
                self.in_modal(*i)
                    && matches!(n.element.widget, Widget::Button { .. } | Widget::Control(_))
                    && n.clip.is_some_and(|r| r.contains(point))
            })
            .map(|(i, _)| i)
    }

    /// Resolve an enabled control beneath the pointer within the active modal.
    pub fn action_at(&self, point: [f32; 2]) -> Option<A> {
        self.hit(point).and_then(|i| self.nodes[i].button())
    }

    pub fn input(&mut self, event: Input) -> Response<A> {
        let before = (self.pressed, self.focus);
        let (consumed, action) = match event {
            Input::Back => {
                if self.pressed.take().is_some() {
                    (true, None)
                } else if self.modal.is_some() {
                    self.set_modal(None)
                        .expect("clearing a modal needs no target");
                    (true, None)
                } else {
                    (false, None)
                }
            }
            Input::Move(p) => (
                self.pressed.is_some(),
                self.pressed.and_then(|i| self.nodes[i].slider(p)),
            ),
            Input::Adjust(delta) => {
                let action = self.focused().and_then(|i| {
                    let Widget::Control(c) = &self.nodes[i].element.widget else {
                        return None;
                    };
                    let index = c
                        .selected
                        .saturating_add_signed(delta as isize)
                        .min(c.actions.len() - 1);
                    Some(c.actions[index])
                });
                (action.is_some(), action)
            }
            Input::Press(p) => {
                let target = self.hit(p);
                let consumed = target.is_some();
                let action = target.and_then(|i| self.nodes[i].slider(p));
                self.pressed = target.filter(|&i| self.nodes[i].button().is_some());
                if self.pressed.is_some() {
                    self.focus = self.pressed;
                }
                (consumed, action)
            }
            Input::Release(p) => {
                let capture = self.pressed.take();
                let target = self.hit(p);
                (
                    capture.is_some() || target.is_some(),
                    target
                        .filter(|&i| Some(i) == capture)
                        .and_then(|i| self.nodes[i].slider(p).or_else(|| self.nodes[i].button())),
                )
            }
            Input::Cancel => (self.pressed.take().is_some(), None),
            Input::Activate => {
                let a = self.focused_action();
                (a.is_some(), a)
            }
            Input::Navigate(direction) => {
                let from = self
                    .focused()
                    .and_then(|i| self.nodes[i].clip)
                    .map(Rect::center);
                let candidates = self
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(i, n)| self.in_modal(*i) && n.button().is_some());
                let next = candidates
                    .filter_map(|(i, n)| {
                        let p = n.clip?.center();
                        let Some(from) = from else {
                            return Some((0., i));
                        };
                        let dx = p[0] - from[0];
                        let dy = p[1] - from[1];
                        let (along, across) = match direction {
                            Direction::Left => (-dx, dy),
                            Direction::Right => (dx, dy),
                            Direction::Up => (-dy, dx),
                            Direction::Down => (dy, dx),
                        };
                        (along > 0.).then_some((along + 2. * across.abs(), i))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, i)) = next {
                    self.focus = Some(i);
                }
                (next.is_some(), None)
            }
            Input::FocusNext | Input::FocusPrevious => {
                let len = self.nodes.len();
                let forward = matches!(event, Input::FocusNext);
                let start =
                    self.focused()
                        .unwrap_or(if forward { len.saturating_sub(1) } else { 0 });
                for step in 1..=len {
                    let i = if forward {
                        (start + step) % len
                    } else {
                        (start + len - step) % len
                    };
                    if self.in_modal(i) && self.nodes[i].button().is_some() {
                        self.focus = Some(i);
                        break;
                    }
                }
                (self.focus.is_some(), None)
            }
        };
        self.paint_dirty |= before != (self.pressed, self.focus);
        Response {
            consumed: consumed || self.modal.is_some(),
            action,
        }
    }
}

impl<A: Copy> Node<A> {
    fn slider(&self, point: [f32; 2]) -> Option<A> {
        let Widget::Control(c) = &self.element.widget else {
            return None;
        };
        if !c.enabled || c.kind != ControlKind::Slider {
            return None;
        }
        let x = ((point[0] - self.bounds.min[0]) / (self.bounds.max[0] - self.bounds.min[0]))
            .clamp(0., 1.);
        let last = c.actions.len() - 1;
        Some(c.actions[((f64::from(x) * last as f64).round() as usize).min(last)])
    }
    pub(super) fn button(&self) -> Option<A> {
        match self.element.widget {
            Widget::Control(ref c) if c.enabled && self.clip.is_some() => {
                let index = if c.kind == ControlKind::Slider {
                    c.selected
                } else {
                    (c.selected + 1) % c.actions.len()
                };
                Some(c.actions[index])
            }
            Widget::Button {
                action,
                enabled: true,
            } if self.clip.is_some() => Some(action),
            _ => None,
        }
    }
}
