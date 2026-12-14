use super::{KeyCode, WindowControls, poll_gamepad};
use crate::{
    input::{Button, DeviceInput, PointerPhase, Wheel},
    math::Vec2,
};

pub struct WindowInput<A> {
    pub devices: DeviceInput<A>,
    pub gamepad_slot: Option<u32>,
    quit_key: KeyCode,
    quit: bool,
}

impl<A: Eq + Copy> WindowInput<A> {
    pub fn request_quit(&mut self) {
        self.quit = true;
    }
    pub fn new(devices: DeviceInput<A>, quit_key: KeyCode) -> Self {
        Self {
            devices,
            gamepad_slot: Some(0),
            quit_key,
            quit: false,
        }
    }
}

impl<A: Eq + Copy> WindowControls for WindowInput<A> {
    fn cursor_moved(&mut self, [x, y]: [f64; 2]) {
        self.devices
            .mouse(PointerPhase::Move(Vec2::new(x as f32, y as f32)));
    }
    fn mouse_wheel(&mut self, wheel: Wheel) {
        self.devices.scroll(wheel);
    }
    fn mouse_motion(&mut self, [x, y]: [f64; 2]) {
        self.devices.mouse_motion(Vec2::new(x as f32, y as f32));
    }
    fn key(&mut self, key: KeyCode, pressed: bool) {
        if !self.devices.focused() {
            return;
        }
        self.quit |= pressed && key == self.quit_key;
        let usage = match key {
            KeyCode::ControlLeft => 224,
            KeyCode::ShiftLeft => 225,
            KeyCode::ControlRight => 228,
            KeyCode::ShiftRight => 229,
            KeyCode::KeyA => 4,
            KeyCode::KeyB => 5,
            KeyCode::KeyC => 6,
            KeyCode::KeyD => 7,
            KeyCode::KeyE => 8,
            KeyCode::KeyF => 9,
            KeyCode::KeyG => 10,
            KeyCode::KeyH => 11,
            KeyCode::KeyI => 12,
            KeyCode::KeyJ => 13,
            KeyCode::KeyK => 14,
            KeyCode::KeyL => 15,
            KeyCode::KeyM => 16,
            KeyCode::KeyN => 17,
            KeyCode::KeyO => 18,
            KeyCode::KeyP => 19,
            KeyCode::KeyQ => 20,
            KeyCode::KeyR => 21,
            KeyCode::KeyS => 22,
            KeyCode::KeyT => 23,
            KeyCode::KeyU => 24,
            KeyCode::KeyV => 25,
            KeyCode::KeyW => 26,
            KeyCode::KeyX => 27,
            KeyCode::KeyY => 28,
            KeyCode::KeyZ => 29,
            KeyCode::Digit1 => 30,
            KeyCode::Digit2 => 31,
            KeyCode::Digit3 => 32,
            KeyCode::Digit4 => 33,
            KeyCode::Digit5 => 34,
            KeyCode::Digit6 => 35,
            KeyCode::Digit7 => 36,
            KeyCode::Digit8 => 37,
            KeyCode::Digit9 => 38,
            KeyCode::Digit0 => 39,
            KeyCode::Enter => 40,
            KeyCode::Escape => 41,
            KeyCode::Backspace => 42,
            KeyCode::Tab => 43,
            KeyCode::Space => 44,
            KeyCode::Minus => 45,
            KeyCode::Equal => 46,
            KeyCode::BracketLeft => 47,
            KeyCode::BracketRight => 48,
            KeyCode::Backslash => 49,
            KeyCode::Semicolon => 51,
            KeyCode::Quote => 52,
            KeyCode::Backquote => 53,
            KeyCode::Comma => 54,
            KeyCode::Period => 55,
            KeyCode::Slash => 56,
            KeyCode::CapsLock => 57,
            KeyCode::F1 => 58,
            KeyCode::F2 => 59,
            KeyCode::F3 => 60,
            KeyCode::F4 => 61,
            KeyCode::F5 => 62,
            KeyCode::F6 => 63,
            KeyCode::F7 => 64,
            KeyCode::F8 => 65,
            KeyCode::F9 => 66,
            KeyCode::F10 => 67,
            KeyCode::F11 => 68,
            KeyCode::F12 => 69,
            KeyCode::Insert => 73,
            KeyCode::Home => 74,
            KeyCode::PageUp => 75,
            KeyCode::Delete => 76,
            KeyCode::End => 77,
            KeyCode::PageDown => 78,
            KeyCode::AltLeft => 226,
            KeyCode::AltRight => 230,
            KeyCode::ArrowRight => 79,
            KeyCode::ArrowLeft => 80,
            KeyCode::ArrowDown => 81,
            KeyCode::ArrowUp => 82,
            _ => return,
        };
        self.devices.button(Button::Key(usage), pressed);
    }
    fn poll_devices(&mut self) {
        if self.devices.focused()
            && let Some(slot) = self.gamepad_slot
        {
            self.devices.gamepad(poll_gamepad(slot));
        }
    }
    fn mouse_button(&mut self, button: u16, down: bool) {
        self.devices.mouse(if down {
            PointerPhase::Down(button)
        } else {
            PointerPhase::Up(button)
        });
    }
    fn quit_requested(&self) -> bool {
        self.quit
    }
    fn focus_lost(&mut self) {
        self.devices.focus(false);
    }
    fn focus_gained(&mut self) {
        self.devices.focus(true);
    }
}
