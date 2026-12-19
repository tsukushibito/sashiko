use super::*;
use winit::event::{ElementState, Ime, WindowEvent};
use winit::keyboard::PhysicalKey;

pub(super) struct Controls {
    pub interactive: bool,
    pub cursor: [f32; 2],
    pub mouse: [bool; 3],
    pub look: [f32; 2],
    pub scroll: f32,
    pub typing: bool,
    pub moves: [bool; 7],
    pub ctrl: bool,
    pub events: Vec<Input>,
}

pub(super) enum Input {
    Key(KeyCode, bool),
    Pointer([f32; 2], bool),
    Text(String),
    Composition(String),
    Blur,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            interactive: false,
            cursor: [720., 405.],
            mouse: [false; 3],
            look: [0.; 2],
            scroll: 0.,
            typing: false,
            moves: [false; 7],
            ctrl: false,
            events: Vec::with_capacity(64),
        }
    }
}
impl WindowControls for Controls {
    fn window_input(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::ModifiersChanged(m) => self.ctrl = m.state().control_key(),
            WindowEvent::Ime(Ime::Commit(text)) if self.typing => {
                self.events.push(Input::Composition(String::new()));
                self.events.push(Input::Text(text.clone()));
                return true;
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) if self.typing => {
                self.events.push(Input::Composition(text.clone()));
                return true;
            }
            WindowEvent::KeyboardInput { event: e, .. }
                if self.typing && e.state == ElementState::Pressed =>
            {
                if let PhysicalKey::Code(k) = e.physical_key {
                    if self.ctrl
                        || matches!(
                            k,
                            KeyCode::Escape
                                | KeyCode::Enter
                                | KeyCode::NumpadEnter
                                | KeyCode::Backspace
                        )
                    {
                        self.events.push(Input::Key(k, self.ctrl));
                    } else if let Some(s) = e
                        .text
                        .as_deref()
                        .filter(|s| s.chars().any(|c| !c.is_control()))
                    {
                        self.events.push(Input::Text(s.to_owned()));
                    }
                }
                return true;
            }
            _ => (),
        }
        false
    }
    fn key(&mut self, key: KeyCode, down: bool) {
        use KeyCode::*;
        if let Some(i) = [KeyA, KeyD, KeyW, KeyS, KeyQ, KeyE, ShiftLeft]
            .iter()
            .position(|&k| k == key)
        {
            self.moves[i] = down && !self.ctrl && !self.typing;
        }
        if self.interactive && down {
            self.events.push(Input::Key(key, self.ctrl));
        }
    }
    fn mouse_wheel(&mut self, w: sashiko::input::Wheel) {
        self.scroll += w.lines.y() + w.pixels.y() / 60.;
    }
    fn mouse_motion(&mut self, d: [f64; 2]) {
        if self.mouse[2] {
            self.look[0] += d[0] as f32;
            self.look[1] += d[1] as f32;
        }
    }
    fn cursor_moved(&mut self, p: [f64; 2]) {
        self.cursor = p.map(|x| x as f32);
    }
    fn mouse_button(&mut self, k: u16, down: bool) {
        if let Some(button) = self.mouse.get_mut(k as usize) {
            *button = down;
        }
        if self.interactive && k == 0 {
            self.events.push(Input::Pointer(self.cursor, down));
        }
    }
    fn focus_lost(&mut self) {
        self.ctrl = false;
        self.moves.fill(false);
        self.mouse.fill(false);
        self.look.fill(0.);
        if self.interactive {
            self.events.push(Input::Blur);
        }
    }
}
