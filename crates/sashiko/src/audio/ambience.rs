//! Both weather labs render the same stereo loops. QA needs no audio endpoint.
use crate::{audio::*, environment::Ambience};
mod stream;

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

// Deterministic, seamless rustle beds. The envelope follows contacts,
// not the camera speed. Longer blades carry a slower burst of noise.
fn rustle_clip(kind: usize) -> Result<AudioClip, AudioError> {
    let wet = kind % 2 == 1;
    let tall = kind >= 2;
    let mut frames = vec![[0.; 2]; LENGTH];
    let (mut low, mut high, mut grain) = (0., 0., 0.);
    for _ in 0..2 {
        let mut seed = 0x58f2a17u32 ^ (kind as u32 * 36261);
        for frame in &mut frames {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let x = (seed >> 8) as f32 / 8388608. - 1.;
            grain = if seed & 255 == 0 {
                1.
            } else {
                grain * if tall { 0.996 } else { 0.985 }
            };
            low += (x - low) * if tall { 0.071 } else { 0.16 };
            high += (x - high) * if wet { 0.32 } else { 0.79 };
            *frame = [(high - low) * (0.095 + 0.29 * grain); 2];
        }
    }
    AudioClip::pcm(frames, RATE)?.with_loop(0, LENGTH as u64)
}
pub struct Sound {
    stream: Option<stream::Stream>,
    leaves: Option<[VoiceId; 4]>,
    pub grass_enabled: bool,
    pub grass_levels: [f32; 4],
    grass_pan: f32,
    control: AudioController,
    voices: [VoiceId; 2],
    offline: Option<AudioRenderer>,
    device: Option<AudioOutput>,
    pub enabled: [bool; 2],
    pub levels: [f32; 2],
    pub rms: f32,
    pub block: Box<[[f32; 2]; BLOCK]>,
}

impl Sound {
    pub fn new(device: bool) -> Result<Self, AudioError> {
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
            stream: None,
            leaves: None,
            grass_enabled: true,
            grass_levels: [0.; 4],
            grass_pan: 0.,
            device,
            offline,
            enabled: [true; 2],
            levels: [0.; 2],
            rms: 0.,
            block: Box::new([[0.; 2]; BLOCK]),
        })
    }

    /// Share the live output with game effects. Poll completed one-shots on
    /// this controller. After a device loss it returns None, and handles
    /// obtained before the switch to offline ambience must be discarded.
    pub fn live_controller(&mut self) -> Option<&mut AudioController> {
        self.device.as_ref().map(|_| &mut self.control)
    }

    pub fn prepare_grass(&mut self) -> Result<(), AudioError> {
        if self.leaves.is_none() {
            let mut ids = [self.voices[0]; 4];
            for (i, id) in ids.iter_mut().enumerate() {
                let source = self.control.register(rustle_clip(i)?)?;
                *id = self.control.play(
                    source,
                    Play {
                        bus: BusId::AMBIENCE,
                        looping: true,
                        gain: 0.,
                        ..Default::default()
                    },
                )?;
            }
            self.leaves = Some(ids);
        }
        Ok(())
    }
    pub fn rustle(&mut self, gains: [f32; 4], pan: f32) -> Result<(), AudioError> {
        let Some(voices) = self.leaves else {
            return Ok(());
        };
        let pan = pan.clamp(-0.82, 0.82);
        for (i, id) in voices.into_iter().enumerate() {
            let target = if self.grass_enabled {
                gains[i].clamp(0., 1.)
            } else {
                0.
            };
            if self.grass_levels[i] != target {
                let fade = if target > self.grass_levels[i] {
                    RATE / 100
                } else {
                    RATE / 15
                };
                self.control.gain(id, target, fade)?;
                self.grass_levels[i] = target;
            }
            if self.grass_pan != pan && target > 0. {
                self.control.pan(id, pan)?;
            }
        }
        self.grass_pan = pan;
        Ok(())
    }
    pub fn live(&self) -> bool {
        self.device.is_some()
    }

    pub fn update(&mut self, input: Ambience) -> Result<(), AudioError> {
        if self.device.as_ref().is_some_and(AudioOutput::disconnected) {
            let enabled = self.enabled;
            let leaves = self.leaves.is_some();
            let stream = self.stream.is_some();
            let active = self.grass_enabled;
            *self = Self::new(false)?;
            if leaves {
                self.prepare_grass()?;
            }
            if stream {
                self.prepare_stream()?;
            }
            self.grass_enabled = active;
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

    pub fn faults(&self) -> u64 {
        let s = self.control.stats();
        s.underruns + s.rejected + s.missed_starts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_envelopes_return_to_silence() {
        let mut sound = Sound::new(false).unwrap();
        sound.prepare_grass().unwrap();
        for i in 0..4 {
            let mut g = [0.; 4];
            g[i] = 0.83;
            sound
                .rustle(g, if i % 2 == 0 { -0.75 } else { 0.75 })
                .unwrap();
            sound.update(Ambience::default()).unwrap();
            assert!(sound.rms > 0.);
            let power = |ch: usize| sound.block.iter().map(|f| f[ch] * f[ch]).sum::<f32>();
            assert!(power(i % 2) > power(1 - i % 2));
            sound.rustle([0.; 4], 0.).unwrap();
            for _ in 0..7 {
                sound.update(Ambience::default()).unwrap();
            }
            assert_eq!(sound.rms, 0.);
        }
        assert_eq!(sound.faults(), 0);
    }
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
