//! Client-area coordinates are in physical pixels, with positive y down.
use sashiko_math::Vec2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerId {
    Mouse,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerPhase {
    Move(Vec2),
    Down(u16),
    Up(u16),
    Cancel,
}

/// Application-level drag ownership. Keep one slot per captured pointer.
/// Route moves to the owner even outside its bounds. Deliver the terminal
/// event to that owner, releasing the slot on matching up or cancellation.
#[derive(Debug)]
pub struct PointerCapture<T>(Option<(PointerId, u16, T)>);

impl<T> Default for PointerCapture<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Copy> PointerCapture<T> {
    pub fn capture(&mut self, id: PointerId, button: u16, target: T) -> bool {
        if self.0.is_some() {
            return false;
        }
        self.0 = Some((id, button, target));
        true
    }

    pub fn route(&mut self, id: PointerId, phase: PointerPhase) -> Option<T> {
        let (pointer, button, target) = self.0?;
        if id != pointer {
            return None;
        }
        if phase == PointerPhase::Cancel || phase == PointerPhase::Up(button) {
            self.0 = None;
        }
        Some(target)
    }
}

/// Keep the native scroll units separate. A line's size is a UI decision.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wheel {
    pub lines: Vec2,
    pub pixels: Vec2,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_survives_other_buttons_and_ends_on_release_or_cancel() {
        let mut drag = PointerCapture::default();
        let mouse = PointerId::Mouse;
        for end in [PointerPhase::Up(0), PointerPhase::Cancel] {
            assert!(drag.capture(mouse, 0, 42));
            assert!(!drag.capture(mouse, 1, 1));
            assert_eq!(drag.route(mouse, PointerPhase::Up(1)), Some(42));
            assert_eq!(
                drag.route(mouse, PointerPhase::Move(Vec2::new(-1., 30.))),
                Some(42)
            );
            assert_eq!(drag.route(mouse, end), Some(42));
            assert_eq!(drag.route(mouse, PointerPhase::Move(Vec2::ZERO)), None);
        }
    }
}
