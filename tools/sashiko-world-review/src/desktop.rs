//! winit input and prepared UI textures for a project-owned Windows renderer.
mod textures;
pub use sashiko_ui_renderer::surface::native_program;
pub use textures::Textures;

use crate::studio::{Action, Desk, Event, Key, Modifiers, Pointer};
use sashiko::window::{KeyCode, NativeWindow, WindowControls, WindowEvent};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{Ime, MouseButton, MouseScrollDelta},
    keyboard::{ModifiersState, PhysicalKey},
    window::CursorIcon,
};

enum Pending {
    Ui(Event),
    Paste,
}

#[derive(Default)]
pub struct NativeInput {
    queue: Vec<Pending>,
    scale: f64,
    size: [u32; 2],
    mods: ModifiersState,
    ime: bool,
    quit: bool,
    cursor: [f32; 2],
    icon: Option<CursorIcon>,
    field: Option<([i32; 2], u32)>,
}
impl NativeInput {
    pub fn attach(&mut self, window: &NativeWindow) {
        self.scale = window.scale_factor();
        self.size = window.inner_size().into();
        window.set_min_inner_size(Some(winit::dpi::LogicalSize::new(920., 650.)));
    }
    pub fn stop(&mut self) {
        self.quit = true;
    }
    pub fn logical(&self) -> [f32; 2] {
        let [w, h] = self.size.map(|n| n as f32 / self.scale.max(0.1) as f32);
        [w.max(920.), h.max(650.)]
    }
    fn logical_point(&self, [x, y]: [f64; 2]) -> [f32; 2] {
        let [w, h] = self.logical();
        [
            x as f32 * w / self.size[0].max(1) as f32,
            y as f32 * h / self.size[1].max(1) as f32,
        ]
    }
    pub fn process(&mut self, desk: &mut Desk) -> crate::Result<bool> {
        let size = self.logical();
        let mut prepared = false;
        for pending in self.queue.drain(..) {
            // A preceding event in this batch can open a modal or change
            // selection. Refresh hit targets before the next discrete input.
            // Keep pointer motion and text runs coalesced until then.
            if matches!(
                pending,
                Pending::Paste
                    | Pending::Ui(Event::Button(..) | Event::Key(_, true, _) | Event::Wheel(_))
            ) {
                prepared |= desk.prepare(size)?;
            }
            let event = match pending {
                Pending::Ui(event) => event,
                Pending::Paste => {
                    if desk.field_cursor().is_none() {
                        continue;
                    }
                    match clipboard_win::get_clipboard_string() {
                        Ok(s) => Event::Text(s),
                        Err(e) => {
                            desk.report(format!("貼り付けできませんでした ({e})"));
                            continue;
                        }
                    }
                }
            };
            if let Err(e) = desk.event(event) {
                desk.report(e);
            }
            if let Some(s) = desk.take_copy()
                && let Err(e) = clipboard_win::set_clipboard_string(&s)
            {
                desk.report(format!("コピーできませんでした ({e})"));
            }
        }
        Ok(prepared)
    }
    pub fn cursor(&mut self, desk: &Desk, window: &NativeWindow) {
        let next = desk.field_cursor().map(|r| {
            let [w, h] = self.logical();
            let [sx, sy] = [self.size[0] as f32 / w, self.size[1] as f32 / h];
            (
                [(r.min[0] * sx) as i32, (r.min[1] * sy) as i32],
                (r.size()[1] * sy).ceil() as u32,
            )
        });
        if self.field != next {
            if next.is_some() != self.field.is_some() {
                window.set_ime_allowed(next.is_some());
            }
            if let Some(([x, y], h)) = next {
                window.set_ime_cursor_area(PhysicalPosition::new(x, y), PhysicalSize::new(1u32, h));
            }
            self.field = next;
        }
        let icon = match desk.ui().action_at(self.cursor) {
            Some(Action::Canvas) => CursorIcon::Crosshair,
            Some(Action::Edit) => CursorIcon::Text,
            Some(Action::Left | Action::Right | Action::Divider) => CursorIcon::EwResize,
            Some(_) => CursorIcon::Pointer,
            None => CursorIcon::Default,
        };
        if self.icon != Some(icon) {
            self.icon = Some(icon);
            window.set_cursor(icon);
        }
    }
    fn modifiers(&self) -> Modifiers {
        Modifiers {
            ctrl: self.mods.control_key(),
            shift: self.mods.shift_key(),
        }
    }
    fn push(&mut self, ev: Event) {
        self.queue.push(Pending::Ui(ev));
    }
}
impl WindowControls for NativeInput {
    fn quit_requested(&self) -> bool {
        self.quit
    }
    fn key(&mut self, _: KeyCode, _: bool) {}
    fn window_input(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::Resized(size) => {
                self.size = (*size).into();
                return false;
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor;
                return false;
            }
            WindowEvent::Focused(false) => {
                self.ime = false;
                self.mods = ModifiersState::empty();
                self.push(Event::Blur);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = self.logical_point((*position).into());
                self.push(Event::Move(self.cursor));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => Pointer::Left,
                    MouseButton::Right => Pointer::Right,
                    MouseButton::Middle => Pointer::Middle,
                    _ => return true,
                };
                self.push(Event::Button(b, state.is_pressed(), self.modifiers()));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, n) => *n,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 54.) as f32,
                };
                self.push(Event::Wheel(d));
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::Ime(Ime::Preedit(text, range)) => {
                self.ime = !text.is_empty();
                self.push(Event::Compose(text.clone(), *range));
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.ime = false;
                self.push(Event::Text(text.clone()));
            }
            WindowEvent::Ime(Ime::Disabled) => {
                self.ime = false;
                self.push(Event::Compose(String::new(), None));
            }
            WindowEvent::KeyboardInput {
                event: e,
                is_synthetic: false,
                ..
            } => {
                let mods = self.modifiers();
                let down = e.state.is_pressed();
                if self.ime && down {
                    return true;
                }
                if let PhysicalKey::Code(code) = e.physical_key {
                    if down && mods.ctrl && code == KeyCode::KeyV {
                        self.queue.push(Pending::Paste);
                    }
                    if let Some(k) = map_key(code)
                        && (!e.repeat
                            || matches!(
                                k,
                                Key::Backspace
                                    | Key::Delete
                                    | Key::Left
                                    | Key::Right
                                    | Key::Up
                                    | Key::Down
                            ))
                    {
                        self.push(Event::Key(k, down, mods));
                    }
                }
                if down
                    && !mods.ctrl
                    && !self.mods.alt_key()
                    && let Some(s) = e.text.as_ref()
                    && !s.chars().any(char::is_control)
                {
                    self.push(Event::Text(s.to_string()));
                }
            }
            _ => return false,
        }
        true
    }
}
fn map_key(code: KeyCode) -> Option<Key> {
    use KeyCode::*;
    Some(match code {
        KeyA => Key::A,
        KeyC => Key::C,
        KeyD => Key::D,
        KeyE => Key::E,
        KeyQ => Key::Q,
        KeyS => Key::S,
        KeyT => Key::T,
        KeyW => Key::W,
        KeyX => Key::X,
        KeyY => Key::Y,
        KeyZ => Key::Z,
        ShiftLeft | ShiftRight => Key::Shift,
        Home => Key::Home,
        End => Key::End,
        ArrowUp => Key::Up,
        ArrowDown => Key::Down,
        ArrowLeft => Key::Left,
        ArrowRight => Key::Right,
        Enter | NumpadEnter => Key::Enter,
        Backspace => Key::Backspace,
        Space => Key::Space,
        Tab => Key::Tab,
        Escape => Key::Escape,
        Delete => Key::Delete,
        _ => return None,
    })
}
