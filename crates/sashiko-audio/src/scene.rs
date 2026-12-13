//! Map committed game updates to localized sound cues.
use crate::{AudioController, AudioError, ClipId, Play, RATE, Result, VoiceId};

/// Map fixed ticks to the audio clock without cumulative fractional drift.
#[derive(Clone, Copy, Debug)]
pub struct TickClock {
    start: u64,
    hz: std::num::NonZeroU32,
    last: Option<u64>,
}
impl TickClock {
    pub fn new(start: u64, hz: std::num::NonZeroU32) -> Self {
        Self {
            start,
            hz,
            last: None,
        }
    }
    pub fn frame(&self, tick: u64) -> u64 {
        self.start.saturating_add(
            (tick as u128 * RATE as u128 / self.hz.get() as u128).min(u64::MAX as u128) as u64,
        )
    }
    /// Invoke once per committed update, never once per presentation retry.
    pub fn commit(&mut self, tick: u64) -> Option<u64> {
        if self.last.is_some_and(|n| tick <= n) {
            return None;
        }
        self.last = Some(tick);
        Some(self.frame(tick))
    }
}
#[derive(Clone, Debug)]
pub struct Take {
    pub clip: ClipId,
    pub locale: String,
    pub subtitle: u32,
}
pub struct SoundCue {
    takes: Vec<Take>,
    state: u64,
    last: Option<usize>,
    pub gain_variation: f32,
    pub pitch_variation: f32,
}
impl SoundCue {
    pub fn new(takes: Vec<Take>, seed: u64) -> Result<Self> {
        if takes.is_empty() {
            return Err(AudioError::Invalid);
        }
        Ok(Self {
            takes,
            state: seed,
            last: None,
            gain_variation: 0.,
            pitch_variation: 0.,
        })
    }
    fn random(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.state >> 32) as u32
    }
    /// Empty locale is the fallback. Choose without immediate repetition where possible.
    pub fn trigger(
        &mut self,
        c: &mut AudioController,
        locale: &str,
        mut p: Play,
    ) -> Result<VoiceId> {
        let locale = if self.takes.iter().any(|v| v.locale == locale) {
            locale
        } else {
            ""
        };
        let choices = self.takes.iter().filter(|v| v.locale == locale).count();
        if choices == 0 {
            return Err(AudioError::Invalid);
        }
        let mut choice = self.random() as usize % choices;
        let mut i = self
            .takes
            .iter()
            .enumerate()
            .filter(|(_, v)| v.locale == locale)
            .nth(choice)
            .unwrap()
            .0;
        if Some(i) == self.last && choices > 1 {
            choice = (choice + 1) % choices;
            i = self
                .takes
                .iter()
                .enumerate()
                .filter(|(_, v)| v.locale == locale)
                .nth(choice)
                .unwrap()
                .0;
        }
        let rand = |x: u32| x as f32 / u32::MAX as f32 * 2. - 1.;
        p.gain *= 1. + rand(self.random()) * self.gain_variation;
        p.semitones += rand(self.random()) * self.pitch_variation;
        p.subtitle = self.takes[i].subtitle;
        let v = c.play(self.takes[i].clip, p)?;
        self.last = Some(i);
        Ok(v)
    }
}
