//! Prepared PCM and streamed clips.
use crate::{AudioError, Frame, Result};
use std::sync::Arc;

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
    /// All source frames for a resident clip. Streaming clips expose no partial cache.
    pub fn resident_pcm(&self) -> Option<&[Frame]> {
        self.cache.is_none().then_some(self.samples.as_slice())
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
}
