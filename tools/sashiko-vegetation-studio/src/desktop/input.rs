use super::{
    Result,
    editor::{Action, Editor},
    panel::{MIN, Panel},
};
use sashiko::window::{KeyCode, NativeWindow, WindowControls, WindowEvent};
use std::path::PathBuf;
use winit::{
    event::{MouseButton, MouseScrollDelta},
    keyboard::PhysicalKey,
    window::CursorIcon,
};

enum Event {
    Move([f32; 2]),
    Press(MouseButton),
    Release,
    Wheel(f32),
    Key(KeyCode, bool, String),
    Open(PathBuf),
}
#[derive(Default)]
pub struct Input {
    commands: Vec<Event>,
    ctrl: bool,
    movement: [bool; 7],
    icon: Option<CursorIcon>,
}
impl WindowControls for Input {
    fn key(&mut self, _: KeyCode, _: bool) {}
    fn window_input(&mut self, event: &WindowEvent) -> bool {
        let cmd = match event {
            WindowEvent::CursorMoved { position, .. } => {
                Event::Move([position.x as f32, position.y as f32])
            }
            WindowEvent::MouseInput { button, state, .. } if state.is_pressed() => {
                Event::Press(*button)
            }
            WindowEvent::MouseInput { .. } => Event::Release,
            WindowEvent::MouseWheel { delta, .. } => Event::Wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => (p.y / 48.) as f32,
            }),
            WindowEvent::ModifiersChanged(m) => {
                self.ctrl = m.state().control_key();
                return true;
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return false;
                };
                use KeyCode::*;
                if let Some(i) = [KeyW, KeyS, KeyA, KeyD, KeyQ, KeyE, ShiftLeft]
                    .iter()
                    .position(|&k| k == key)
                {
                    self.movement[i] = event.state.is_pressed() && !self.ctrl;
                }
                if !event.state.is_pressed()
                    || event.repeat
                        && matches!(key, KeyG | KeyU | KeyV | KeyI | KeyP | KeyY | Space)
                {
                    return true;
                }
                Event::Key(
                    key,
                    self.ctrl,
                    event.text.as_deref().unwrap_or_default().to_owned(),
                )
            }
            WindowEvent::DroppedFile(path) => Event::Open(path.clone()),
            WindowEvent::Focused(false) => {
                self.ctrl = false;
                self.movement.fill(false);
                Event::Release
            }
            _ => return false,
        };
        if matches!(cmd, Event::Move(_)) && matches!(self.commands.last(), Some(Event::Move(_))) {
            self.commands.pop();
        }
        self.commands.push(cmd);
        true
    }
}

pub fn logical(w: &NativeWindow) -> [f32; 2] {
    let size: [u32; 2] = w.inner_size().into();
    std::array::from_fn(|i| (size[i] as f32 / w.scale_factor() as f32).max(MIN[i]))
}

impl Input {
    pub fn walk(&self, e: &mut Editor, seconds: f32) {
        if e.in_field() && !self.ctrl && e.entry.is_none() {
            let [w, s, a, d, q, r, fast] = self.movement.map(|b| i32::from(b) as f32);
            let step = seconds.min(0.1)
                * if e.meadow.walking {
                    if e.meadow.running || fast > 0. {
                        5.5
                    } else {
                        2.5
                    }
                } else {
                    3. + 9. * fast
                };
            e.meadow
                .walk
                .advance((d - a) * step, (w - s) * step, (r - q) * step);
        }
    }
    pub fn apply(
        &mut self,
        window: &NativeWindow,
        panel: &mut Panel,
        e: &mut Editor,
    ) -> Result<()> {
        let size = logical(window);
        if panel.size != size {
            e.dirty = true;
        }
        let physical: [u32; 2] = window.inner_size().into();
        for event in self.commands.drain(..) {
            let action = match event {
                Event::Move(xy) => {
                    let point =
                        std::array::from_fn(|i| xy[i] * size[i] / physical[i].max(1) as f32);
                    let hover = panel.target(point).map(|(_, a)| a);
                    if e.hover != hover {
                        e.hover = hover;
                        e.dirty = true;
                    }
                    e.motion(point, size[1])
                }
                Event::Press(button) => {
                    if e.dirty {
                        panel.prepare(e, size)?;
                    }
                    if let Some((area, a)) = panel.target(e.cursor) {
                        e.activate(a, area, button)
                    } else {
                        Ok(())
                    }
                }
                Event::Release => {
                    e.release();
                    Ok(())
                }
                Event::Wheel(v) => {
                    if e.hover == Some(Action::Canvas) {
                        if e.in_field() {
                            e.meadow.walk.advance(0., 0., v * 0.3)
                        } else {
                            e.orbit.zoom = (e.orbit.zoom * 1.12f32.powf(v)).clamp(0.06, 24.);
                        }
                    }
                    Ok(())
                }
                Event::Key(key, ctrl, text) => e.key(key, ctrl, &text),
                Event::Open(path) => e.open(path),
            };
            if let Err(err) = action {
                e.report(err);
            }
        }
        let icon = match e.hover {
            Some(Action::Slide(_)) => CursorIcon::EwResize,
            Some(Action::Curve(_)) => CursorIcon::NsResize,
            Some(Action::Edit(_)) => CursorIcon::Text,
            Some(Action::Canvas) => CursorIcon::Grab,
            Some(_) => CursorIcon::Pointer,
            None => CursorIcon::Default,
        };
        if self.icon != Some(icon) {
            window.set_cursor(icon);
            self.icon = Some(icon);
        }
        Ok(())
    }
}
