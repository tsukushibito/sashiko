//! Read and edit a working copy in source frame units.
use sashiko_audio::{AudioClip, AudioError};
use serde::{Deserialize, Serialize};

/// Destructive edits apply to a freshly decoded working copy, in source frames.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaveEdit {
    pub start: u64,
    pub end: u64,
    pub fade_in: u32,
    pub fade_out: u32,
}
impl WaveEdit {
    /// Extract the half-open range. Looping the result repeats the edited range.
    pub fn apply(self, clip: &AudioClip) -> Result<AudioClip, AudioError> {
        if self.start >= self.end || self.end > clip.frames() {
            return Err(AudioError::Invalid);
        }
        let slice = &clip.resident_pcm().ok_or(AudioError::Invalid)?
            [self.start as usize..self.end as usize];
        let mut samples = slice.to_vec();
        for (i, s) in samples.iter_mut().enumerate() {
            let ramp = |n: usize, duration: u32| {
                if duration == 0 {
                    1.
                } else {
                    (n as f32 / duration as f32).min(1.)
                }
            };
            let level = ramp(i, self.fade_in) * ramp(slice.len() - 1 - i, self.fade_out);
            *s = s.map(|v| v * level);
        }
        AudioClip::pcm(samples, clip.sample_rate())
    }
}

pub fn read_wav(input: impl std::io::Read) -> std::io::Result<AudioClip> {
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
    AudioClip::pcm(frames, spec.sample_rate).map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests;
