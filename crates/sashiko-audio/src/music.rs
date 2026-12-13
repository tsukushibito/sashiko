use crate::{AudioError, RATE, Result};

/// Integer timebase. Derive each beat from the origin, never accumulate rounded periods.
#[derive(Clone, Copy, Debug)]
pub struct MusicTransport {
    origin: u64,
    milli_bpm: u32,
    beats_per_bar: u32,
}
impl MusicTransport {
    pub fn new(origin: u64, milli_bpm: u32, beats_per_bar: u32) -> Result<Self> {
        if !(1000..=1000000).contains(&milli_bpm) || !(1..=64).contains(&beats_per_bar) {
            return Err(AudioError::Invalid);
        }
        Ok(Self {
            origin,
            milli_bpm,
            beats_per_bar,
        })
    }
    pub fn beat(&self, i: u64) -> u64 {
        self.origin.saturating_add(
            (u128::from(i) * 60_000 * RATE as u128 / self.milli_bpm as u128).min(u64::MAX as u128)
                as u64,
        )
    }
    pub fn boundary(&self, earliest: u64, bar: bool) -> u64 {
        let period = if bar {
            u128::from(self.beats_per_bar)
        } else {
            1
        };
        let index = (earliest.saturating_sub(self.origin) as u128 * self.milli_bpm as u128)
            .div_ceil(60_000 * RATE as u128 * period)
            * period;
        self.beat(index as u64)
    }
    pub fn marker(&self, beat: u64, offset: u32) -> u64 {
        self.beat(beat).saturating_add(u64::from(offset))
    }
}
