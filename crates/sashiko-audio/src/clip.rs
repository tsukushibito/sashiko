//! Prepared PCM and streamed clips, direct WAV import and destructive edits on a copy.
use crate::{AudioError, Frame, Result};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Destructive edits apply to a freshly decoded working copy, in source frames.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaveEdit {
    pub start: u64,
    pub end: u64,
    pub fade_in: u32,
    pub fade_out: u32,
}
pub struct AudioClip {
    pub(crate) samples: Vec<Frame>,
    pub(crate) rate: u32,
    pub(crate) region: Option<[u64; 2]>,
    pub(crate) length: u64,
    pub(crate) extra: usize,
    pub(crate) cache: Option<Arc<crate::asset::Cache>>,
}
impl AudioClip {
    pub fn pcm(samples: Vec<Frame>, rate: u32) -> Result<Self> {
        if !(1..=384000).contains(&rate)
            || samples.is_empty()
            || samples.iter().flatten().any(|x| !(-1.0..=1.0).contains(x))
        {
            return Err(AudioError::Invalid);
        }
        Ok(Self::from_validated_pcm(samples, rate))
    }

    // The importer has checked the rate and all samples, including nonempty length.
    pub(crate) fn from_validated_pcm(samples: Vec<Frame>, rate: u32) -> Self {
        Self {
            length: samples.len() as u64,
            samples,
            rate,
            region: None,
            cache: None,
            extra: 0,
        }
    }
    pub fn mono(samples: &[f32], rate: u32) -> Result<Self> {
        Self::pcm(samples.iter().map(|&x| [x, x]).collect(), rate)
    }
    pub fn frames(&self) -> u64 {
        self.length
    }
    /// Extract the half-open range. Looping the result repeats the edited range.
    pub fn edited(self, edit: WaveEdit) -> Result<Self> {
        if self.cache.is_some() || edit.start >= edit.end || edit.end > self.length {
            return Err(AudioError::Invalid);
        }
        let slice = &self.samples[edit.start as usize..edit.end as usize];
        let mut samples = slice.to_vec();
        for (i, s) in samples.iter_mut().enumerate() {
            let ramp = |n: usize, duration: u32| {
                if duration == 0 {
                    1.
                } else {
                    (n as f32 / duration as f32).min(1.)
                }
            };
            let level = ramp(i, edit.fade_in) * ramp(slice.len() - 1 - i, edit.fade_out);
            *s = s.map(|v| v * level);
        }
        Self::pcm(samples, self.rate)
    }
    pub fn with_loop(mut self, start: u64, end: u64) -> Result<Self> {
        if start >= end || end > self.frames() {
            return Err(AudioError::Invalid);
        }
        self.region = Some([start, end]);
        Ok(self)
    }
    pub(crate) fn bounds(&self, looping: bool) -> [u64; 2] {
        if looping && let Some(r) = self.region {
            return r;
        }
        [0, self.frames()]
    }
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }
    pub fn bytes(&self) -> usize {
        self.extra + self.samples.capacity() * std::mem::size_of::<Frame>()
    }
    pub(crate) fn sample(&self, i: u64) -> Option<Frame> {
        match &self.cache {
            Some(c) => c.read(i as usize),
            None => self.samples.get(i as usize).copied(),
        }
    }
    pub fn from_wav(input: impl std::io::Read) -> std::io::Result<Self> {
        let err = |e| std::io::Error::new(std::io::ErrorKind::InvalidData, e);
        let mut w = hound::WavReader::new(input).map_err(err)?;
        let spec = w.spec();
        if !(1..=2).contains(&spec.channels) || !(1..=32).contains(&spec.bits_per_sample) {
            return Err(std::io::Error::other("expected mono/stereo PCM WAV"));
        }
        let mut frames = Vec::new();
        let mut left = 0.;
        let mut push = |i: usize, x: f32| {
            if spec.channels == 1 {
                frames.push([x, x])
            } else if i.is_multiple_of(2) {
                left = x
            } else {
                frames.push([left, x])
            }
        };
        if spec.sample_format == hound::SampleFormat::Float {
            for (i, v) in w.samples::<f32>().enumerate() {
                push(i, v.map_err(err)?);
            }
        } else {
            let scale = 2f32.powi(i32::from(spec.bits_per_sample) - 1);
            for (i, v) in w.samples::<i32>().enumerate() {
                push(i, v.map_err(err)? as f32 / scale);
            }
        }
        Self::pcm(frames, spec.sample_rate).map_err(std::io::Error::other)
    }
}
