use crate::game::Action;
use sashiko::window::{KeyCode, WindowControls};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Controls {
    held: [bool; 8],
    shift: bool,
    buttons: [bool; 3],
    keys: [bool; 2],
    pending: Action,
    pub exit: Rc<Cell<bool>>,
    pub paused: bool,
    pub active: bool,
    pub clean: bool,
    pub cancel_draw: bool,
}

impl WindowControls for Controls {
    fn focus_gained(&mut self) {
        self.active = true;
    }
    fn focus_lost(&mut self) {
        self.active = false;
        self.pause();
    }
    fn key(&mut self, key: KeyCode, down: bool) {
        use KeyCode::*;
        match key {
            Escape if down => self.exit.set(true),
            KeyP if down && self.paused => self.paused = false,
            KeyP if down => self.pause(),
            KeyH if down => self.clean = !self.clean,
            KeyR if down => {
                self.paused = false;
                self.pending.retry = true;
            }
            _ if self.paused => {}
            ShiftLeft | ShiftRight => self.shift = down,
            KeyJ => {
                self.keys[0] = down;
                self.pending.draw |= down;
            }
            KeyF => self.keys[1] = down,
            KeyK if down => self.pending.slash = true,
            Space if down => self.pending.evade = true,
            _ => {
                if let Some(index) = [
                    KeyW, KeyS, KeyA, KeyD, ArrowLeft, ArrowRight, ArrowUp, ArrowDown,
                ]
                .iter()
                .position(|&k| k == key)
                {
                    self.held[index] = down;
                }
            }
        }
    }
    fn mouse_motion(&mut self, d: [f64; 2]) {
        if self.active && !self.paused {
            self.pending.look[0] += d[0] as f32 * 0.0021;
            self.pending.look[1] -= d[1] as f32 * 0.0021;
        }
    }
    fn mouse_button(&mut self, b: u16, down: bool) {
        if self.paused {
            return;
        }
        if b == 1 && down {
            self.pending.slash = true;
        }
        self.pending.draw |= b == 0 && down;
        if let Some(v) = self.buttons.get_mut(b as usize) {
            *v = down;
        }
    }
    fn quit_requested(&self) -> bool {
        self.exit.get()
    }
}

impl Controls {
    fn pause(&mut self) {
        self.held.fill(false);
        self.shift = false;
        self.keys.fill(false);
        self.buttons.fill(false);
        self.pending = Action::default();
        self.paused = true;
        self.cancel_draw = true;
    }

    pub fn take(&mut self) -> Action {
        let [w, s, a, d, left, right, up, down] = self.held.map(|v| u8::from(v) as f32);
        let mut action = std::mem::take(&mut self.pending);
        action.movement = [d - a, w - s];
        action.focus = self.keys[1] || self.buttons[2];
        action.draw |= self.keys[0] || self.buttons[0];
        action.sprint = self.shift;
        let rate = if action.draw { 0.014 } else { 0.038 };
        action.look[0] += (right - left) * rate;
        action.look[1] += (up - down) * rate * 0.72;
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_can_finish_the_route_with_press_and_release_events() {
        use crate::{Game, pilot, rehearsal::CLEAR};
        use KeyCode::*;

        let mut game = Game::new(&CLEAR).unwrap();
        let mut keys = Controls::default();
        keys.focus_gained();
        let mut previous = [false; 9];
        while !pilot::finished(&game) {
            let a = pilot::input(&game);
            let [x, z] = a.movement;
            let pressed = [
                (KeyW, z > 0.),
                (KeyS, z < 0.),
                (KeyA, x < 0.),
                (KeyD, x > 0.),
                (ShiftLeft, a.sprint),
                (KeyF, a.focus),
                (KeyJ, a.draw),
                (KeyK, a.slash),
                (Space, a.evade),
            ];
            for (last, (key, down)) in previous.iter_mut().zip(pressed) {
                if *last != down {
                    keys.key(key, down);
                    *last = down;
                }
            }
            game.step(&CLEAR, keys.take()).unwrap();
            pilot::validate(&game).unwrap();
        }
    }

    #[test]
    fn losing_focus_clears_held_and_buffered_attacks() {
        let mut c = Controls::default();
        c.focus_gained();
        c.key(KeyCode::KeyW, true);
        c.mouse_button(0, true);
        c.key(KeyCode::Space, true);
        c.focus_lost();
        c.mouse_button(1, true);
        c.focus_gained();
        assert!(c.paused && c.cancel_draw);
        c.key(KeyCode::KeyP, true);
        let a = c.take();
        assert_eq!(a.movement, [0.; 2]);
        assert!(!a.draw && !a.evade && !a.slash && !c.paused);
    }

    #[test]
    fn a_click_between_updates_still_fires_one_short_shot() {
        let mut c = Controls::default();
        c.mouse_button(0, true);
        c.mouse_button(0, false);
        assert!(c.take().draw);
        assert!(!c.take().draw);
    }

    #[test]
    fn retry_from_pause_is_a_single_action() {
        let mut c = Controls::default();
        c.key(KeyCode::KeyP, true);
        c.key(KeyCode::KeyR, true);
        assert!(!c.paused && c.take().retry);
        assert!(!c.take().retry);
    }
}
