//! Integer time is shared by simulation, authoring previews and replay.
use serde::{Deserialize, Serialize};

/// Units in one second. A 60 Hz simulation can change rate in steps of 0.001.
pub const SECOND: u64 = 60_000;
pub const DAY: u64 = 86_400 * SECOND;

/// Elapsed units on three independent tracks. Solar day zero starts at local
/// solar midnight on the first day of the model year. Serialize with the
/// scenario ID, seed, rates and simulation tick to resume a running clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Time {
    pub solar: u64,
    pub weather: u64,
    pub wind: u64,
}

/// Time units per accepted simulation tick. Zero stops the corresponding track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pace {
    pub solar: u32,
    pub weather: u32,
    pub wind: u32,
}

impl Pace {
    pub const REALTIME_60HZ: Self = Self {
        solar: 1000,
        weather: 1000,
        wind: 1000,
    };
}

impl Time {
    /// Handles a single accepted tick and random access with the same arithmetic.
    /// Each track stops at its last representable instant (over nine million years).
    pub fn after(self, ticks: u64, pace: Pace) -> Self {
        let step = |t: u64, rate: u32| t.saturating_add(ticks.saturating_mul(u64::from(rate)));
        Self {
            solar: step(self.solar, pace.solar),
            weather: step(self.weather, pace.weather),
            wind: step(self.wind, pace.wind),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_save_and_random_access_match_batched_ticks() {
        let start = Time {
            solar: 50_000 * DAY - 4,
            weather: SECOND,
            wind: u64::MAX - 30,
        };
        let rates = Pace {
            solar: 48000,
            weather: 0,
            wind: 1,
        };
        let midway = (0..10).fold(start, |c, _| c.after(1, rates));
        let bytes = serde_json::to_vec(&(midway, rates)).unwrap();
        let (t, r): (Time, Pace) = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(t.after(500, Pace::default()), midway);
        assert_eq!(t.after(50, r), start.after(60, rates));
        assert_eq!(t.weather, SECOND);
        assert_eq!(t.after(50, r).wind, u64::MAX);
        assert_eq!(t.solar / DAY, 50_000);
    }
}
