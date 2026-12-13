//! Capacity limits, engine-scoped handles and playback parameters.
use crate::{AudioEmitter, AudioError, Result};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

pub(crate) const GAIN: RangeInclusive<f32> = 0.0..=16.0;
pub(crate) const PAN: RangeInclusive<f32> = -1.0..=1.0;
pub(crate) const SPEED: RangeInclusive<f32> = 0.5..=2.0;
pub(crate) const SEMITONES: RangeInclusive<f32> = -12.0..=12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct VoiceId {
    pub(crate) slot: usize,
    pub(crate) generation: u64,
    pub(crate) engine: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ClipId {
    pub(crate) slot: usize,
    pub(crate) generation: u64,
    pub(crate) engine: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusId(pub usize);
impl BusId {
    pub const MASTER: Self = Self(0);
    pub const MUSIC: Self = Self(1);
    pub const EFFECTS: Self = Self(2);
    pub const GAMEPLAY: Self = Self(3);
    pub const WARNING: Self = Self(4);
    pub const VOICE: Self = Self(5);
    pub const UI: Self = Self(6);
    pub const AMBIENCE: Self = Self(7);
}
#[derive(Clone, Copy, Debug)]
pub struct AudioConfig {
    pub voices: usize,
    pub logical: usize,
    pub clips: usize,
    pub commands: usize,
    pub memory_bytes: usize,
    pub warning_reserve: usize,
    pub hrtf_limit: usize,
}
impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            voices: 64,
            logical: 512,
            clips: 1024,
            commands: 2048,
            memory_bytes: 128 << 20,
            warning_reserve: 2,
            hrtf_limit: 16,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Play {
    pub emitter: AudioEmitter,
    pub subtitle: u32,
    pub kind: u32,
    pub owner: u64,
    pub bus: BusId,
    pub priority: u8,
    pub gain: f32,
    pub pan: f32,
    pub speed: f32,
    pub semitones: f32,
    /// Absolute output frame. Past timestamps start at the next render boundary.
    pub at: u64,
    pub fade_in: u32,
    pub looping: bool,
    /// Per-clip simultaneous instances (0 means unlimited), and minimum output frame interval.
    pub limit: usize,
    pub interval: u64,
}
impl Default for Play {
    fn default() -> Self {
        Self {
            emitter: AudioEmitter::default(),
            subtitle: 0,
            kind: 0,
            owner: 0,
            bus: BusId::EFFECTS,
            priority: 128,
            gain: 1.,
            pan: 0.,
            speed: 1.,
            semitones: 0.,
            at: 0,
            fade_in: 0,
            looping: false,
            limit: 0,
            interval: 0,
        }
    }
}

impl AudioConfig {
    pub(crate) fn validate(&self) -> Result<()> {
        if !(1..=16384).contains(&self.logical)
            || !(1..=self.logical).contains(&self.voices)
            || !(1..=65536).contains(&self.clips)
            || !(1..=65536).contains(&self.commands)
        {
            return Err(AudioError::Invalid);
        }
        Ok(())
    }
}

impl Play {
    pub(crate) fn validate(&self, buses: usize) -> Result<()> {
        if !self.emitter.valid()
            || !SPEED.contains(&self.speed)
            || !SEMITONES.contains(&self.semitones)
            || self.bus.0 >= buses
            || !PAN.contains(&self.pan)
            || !GAIN.contains(&self.gain)
        {
            return Err(AudioError::Invalid);
        }
        Ok(())
    }
}
