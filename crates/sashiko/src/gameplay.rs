//! Deterministic interaction, action timing and small persistent objectives.
use serde::{Deserialize, Serialize};

/// Nearest eligible horizontal interaction in metres. Exactly at the radius is
/// outside. Ties retain author order, so HUD and activation can use one query.
pub fn nearest<T>(
    [x, z]: [f32; 2],
    candidates: impl IntoIterator<Item = (T, [f32; 2], f32)>,
) -> Option<T> {
    let mut best = f32::INFINITY;
    let mut result = None;
    for (id, [a, b], radius) in candidates {
        let distance = (x - a).hypot(z - b);
        if distance < radius && distance < best {
            result = Some(id);
            best = distance;
        }
    }
    result
}

/// One edge can fire at most once. Tick exactly once per simulated step.
/// A press survives the current step plus `grace` future steps.
#[derive(Debug, Default, Clone, Copy)]
pub struct ActionWindow {
    buffered: Option<u8>,
    cooldown: u8,
}
impl ActionWindow {
    pub fn tick(&mut self, pressed: bool, eligible: bool, grace: u8, cooldown: u8) -> bool {
        self.cooldown = self.cooldown.saturating_sub(1);
        if pressed {
            self.buffered = Some(grace);
        }
        if self.cooldown == 0 && eligible && self.buffered.is_some() {
            self.cooldown = cooldown;
            self.buffered = None;
            true
        } else {
            self.buffered = self.buffered.and_then(|n| n.checked_sub(1));
            false
        }
    }
}

/// Up to 64 independent objectives represented by one integer in a save.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Objectives<const N: usize>(u64);

impl<const N: usize> Objectives<N> {
    const ALL: u64 = {
        assert!(N > 0 && N <= 64);
        u64::MAX >> (64 - N)
    };
    pub fn completed() -> Self {
        Self(Self::ALL)
    }
    pub fn complete(self) -> bool {
        self.0 == Self::ALL
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn contains(self, index: usize) -> bool {
        index < N && self.0 & (1 << index) != 0
    }
    pub fn next_missing(self) -> Option<usize> {
        (!self.complete()).then(|| self.0.trailing_ones() as usize)
    }
    /// Returns true only for a newly awarded, valid objective.
    pub fn award(&mut self, index: usize) -> bool {
        if index >= N || self.contains(index) {
            return false;
        }
        self.0 |= 1 << index;
        true
    }
}

impl<'de, const N: usize> Deserialize<'de> for Objectives<N> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let bits = u64::deserialize(d)?;
        if bits > Self::ALL {
            return Err(serde::de::Error::custom("unknown objective bits"));
        }
        Ok(Self(bits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_uses_each_radius_and_stable_order() {
        let choices = [(0, [0., 1.], 1.), (1, [2., 0.], 4.), (2, [0., -2.], 3.)];
        assert_eq!(nearest([0., 0.], choices), Some(1));
        assert_eq!(nearest([0., -2.], choices), Some(2));
        assert_eq!(nearest([9., 0.], choices), None);
    }
    #[test]
    fn buffer_expires_and_respects_recovery() {
        let mut action = ActionWindow::default();
        let mut run = |edge, allowed| action.tick(edge, allowed, 1, 3);
        assert!(!run(true, false));
        assert!(run(false, true));
        assert!(!run(true, true));
        assert!(!run(false, true));
        assert!(!run(false, true));
        assert!(run(true, true));
    }
    #[test]
    fn saves_keep_numeric_representation_and_reject_unknown_bits() {
        let mut progress: Objectives<3> = serde_json::from_str("5").unwrap();
        assert_eq!(progress.next_missing(), Some(1));
        assert!(!progress.award(0));
        assert!(!progress.award(3));
        assert!(progress.award(1));
        assert_eq!(progress.next_missing(), None);
        assert_eq!(serde_json::to_string(&progress).unwrap(), "7");
        assert!(serde_json::from_str::<Objectives<3>>("8").is_err());
        assert!(Objectives::<64>::completed().contains(63));
    }
}
