//! Both weather labs render the same stereo loops. QA needs no audio endpoint.
use sashiko::{audio::*, environment::Ambience};

const BLOCK: usize = RATE as usize / 60;
const LENGTH: usize = RATE as usize * 4;

fn clip(rain: bool) -> Result<AudioClip, AudioError> {
    let mut samples = vec![[0.; 2]; LENGTH];
    for channel in 0..2 {
        let mut low = 0_f32;
        let mut mid = 0_f32;
        let mut event = 0_f32;
        // Run the same circular noise through the filters once to establish
        // their state at the loop boundary. Only the second pass is kept.
        for _ in 0..2 {
            let mut seed = if rain { 0x312c3a1_u32 } else { 0x807f7f1 } + channel as u32;
            for frame in &mut samples {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let white = (seed >> 8) as f32 / 8388608. - 1.;
                if rain {
                    low += 0.054 * (white - low);
                    mid += 0.58 * (white - mid);
                    event = if seed & 1023 == 0 { 1. } else { event * 0.987 };
                    frame[channel] = (mid - low) * (0.15 + 0.18 * event);
                } else {
                    low += 0.006 * (white - low);
                    mid += 0.047 * (white - mid);
                    frame[channel] = 0.48 * (mid - low);
                }
            }
        }
    }
    AudioClip::pcm(samples, RATE)?.with_loop(0, LENGTH as u64)
}

pub(super) struct Sound {
    control: AudioController,
    voices: [VoiceId; 2],
    offline: Option<AudioRenderer>,
    device: Option<AudioOutput>,
    pub(super) enabled: [bool; 2],
    pub(super) levels: [f32; 2],
    pub(super) rms: f32,
    pub(super) block: Box<[[f32; 2]; BLOCK]>,
}

impl Sound {
    pub(super) fn new(device: bool) -> Result<Self, AudioError> {
        let (mut control, renderer) = AudioController::new(AudioConfig::default())?;
        let mut start = |rain| {
            let id = control.register(clip(rain)?)?;
            control.play(
                id,
                Play {
                    bus: BusId::AMBIENCE,
                    looping: true,
                    gain: 0.,
                    ..Default::default()
                },
            )
        };
        let voices = [start(true)?, start(false)?];
        let mut offline = Some(renderer);
        let device = if device {
            let mut output = AudioOutput::new(offline.take().unwrap());
            if let Err(error) = output.connect(None) {
                eprintln!("Audio unavailable ({error}), using offline mixer");
                return Self::new(false);
            }
            Some(output)
        } else {
            None
        };
        Ok(Self {
            control,
            voices,
            device,
            offline,
            enabled: [true; 2],
            levels: [0.; 2],
            rms: 0.,
            block: Box::new([[0.; 2]; BLOCK]),
        })
    }

    pub(super) fn live(&self) -> bool {
        self.device.is_some()
    }

    pub(super) fn update(&mut self, input: Ambience) -> Result<(), AudioError> {
        if self.device.as_ref().is_some_and(AudioOutput::disconnected) {
            let enabled = self.enabled;
            *self = Self::new(false)?;
            self.enabled = enabled;
        }
        for (i, gain) in [input.rain, input.wind].into_iter().enumerate() {
            let target = if self.enabled[i] { gain } else { 0. };
            if self.levels[i] != target {
                self.control.gain(self.voices[i], target, RATE / 20)?;
                self.levels[i] = target;
            }
        }
        if let Some(renderer) = &mut self.offline {
            let block = &mut *self.block;
            renderer.render(block);
            self.rms =
                (block.iter().map(|[l, r]| l * l + r * r).sum::<f32>() / (2 * BLOCK) as f32).sqrt();
        }
        Ok(())
    }

    pub(super) fn faults(&self) -> u64 {
        let s = self.control.stats();
        s.underruns + s.rejected + s.missed_starts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_mix_tracks_each_source_without_gaps_or_clipping() {
        let mut sound = Sound::new(false).unwrap();
        let mut play = |rain, wind, enabled| {
            sound.enabled = enabled;
            for _ in 0..8 {
                sound.update(Ambience { rain, wind }).unwrap();
            }
            sound.rms
        };
        assert_eq!(play(0., 0., [true; 2]), 0.);
        let light = play(0.2, 0., [true; 2]);
        assert!(light > 0. && play(1., 0., [true; 2]) > light * 3.);
        assert_eq!(play(1., 0., [false, true]), 0.);
        assert!(play(1., 1., [false, true]) > 0.);
        assert_eq!(play(1., 1., [false; 2]), 0.);
        assert!(play(1., 1., [true; 2]) > 0.);
        let mut block = [[0.; 2]; BLOCK];
        let mut last = [0.; 2];
        for _ in 0..(LENGTH / BLOCK * 2 + 2) {
            sound.offline.as_mut().unwrap().render(&mut block);
            let mut energy = 0.;
            for f in block {
                assert!(f.iter().all(|x| x.is_finite() && x.abs() < 0.99));
                for i in 0..2 {
                    assert!((f[i] - last[i]).abs() < 0.65);
                }
                last = f;
                energy += f[0] * f[0] + f[1] * f[1];
            }
            assert!(energy > 0.01);
        }
        assert_eq!(sound.faults(), 0);
        assert_eq!(sound.control.stats().active, 2);
    }
}
