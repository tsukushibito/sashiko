//! A diffuse current and a local bed of short damped bubble resonances.
//! The two loops have different periods and share no callback-side state.
use super::*;

pub(super) struct Stream {
    voices: [VoiceId; 2],
    gains: [f32; 2],
    pan: f32,
}

impl Sound {
    /// Prepare once, before the first frame, only where there is flowing water.
    pub fn prepare_stream(&mut self) -> Result<(), AudioError> {
        if self.stream.is_some() {
            return Ok(());
        }
        let mut start = |samples| {
            let clip = self.control.register(samples)?;
            self.control.play(
                clip,
                Play {
                    bus: BusId::AMBIENCE,
                    gain: 0.,
                    looping: true,
                    ..Default::default()
                },
            )
        };
        self.stream = Some(Stream {
            voices: [start(current()?)?, start(bubbles()?)?],
            gains: [0.; 2],
            pan: 0.,
        });
        Ok(())
    }

    /// Overall current and nearby breaking water have separate envelopes.
    pub fn stream(&mut self, gains: [f32; 2], pan: f32) -> Result<(), AudioError> {
        let Some(stream) = self.stream.as_mut() else {
            return Ok(());
        };
        let pan = pan.clamp(-0.72, 0.72);
        for (i, voice) in stream.voices.into_iter().enumerate() {
            let target = gains[i].clamp(0., 1.);
            if stream.gains[i] != target {
                self.control.gain(voice, target, RATE / 12)?;
                stream.gains[i] = target;
            }
            if stream.pan != pan {
                self.control
                    .pan(voice, pan * if i == 0 { 0.54 } else { 1. })?;
            }
        }
        stream.pan = pan;
        Ok(())
    }
}

fn unit(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / 16777216.
}

fn current() -> Result<AudioClip, AudioError> {
    let count = RATE as usize * 6;
    let mut pcm = vec![[0.; 2]; count];
    for channel in 0..2 {
        let (mut low, mut mid, mut high) = (0., 0., 0.);
        let (mut swell, mut spray) = (0., 0.);
        // A complete pass warms the filters to the loop boundary.
        for _ in 0..2 {
            let mut rng = 0x6a323ea ^ (channel as u32 * 0x33114);
            for frame in &mut pcm {
                let x = unit(&mut rng) * 2. - 1.;
                let z = unit(&mut rng) * 2. - 1.;
                low += (x - low) * 0.012;
                mid += (x - mid) * 0.089;
                high += (x - high) * 0.41;
                swell += (z - swell) * 0.00016;
                spray += (z - spray) * 0.0015;
                let rush = (mid - low) * (0.41 + 9. * swell);
                let fizz = (high - mid) * (0.115 + 1.55 * spray);
                frame[channel] = rush + fizz;
            }
        }
    }
    AudioClip::pcm(pcm, RATE)?.with_loop(0, count as u64)
}

fn bubbles() -> Result<AudioClip, AudioError> {
    let count = RATE as usize * 7;
    let mut pcm = vec![[0.; 2]; count];
    let mut rng = 0x59fed714;
    for _ in 0..215 {
        let event = (unit(&mut rng) * count as f32) as usize;
        let pan = unit(&mut rng) * 0.72;
        let gain = 0.035 + 0.072 * unit(&mut rng);
        for _ in 0..4 + (unit(&mut rng) * 9.) as usize {
            let start = event + (unit(&mut rng).powi(2) * 0.095 * RATE as f32) as usize;
            let frequency = 390. + 5450. * unit(&mut rng).powi(2);
            let step = frequency * std::f32::consts::TAU / RATE as f32;
            let decay = (-step * (0.019 + 0.055 * unit(&mut rng))).exp();
            let mut level = gain * (0.28 + unit(&mut rng));
            let mut attack = 1.;
            let mut phase: f32 = 0.;
            // The resonant pitch rises over the first few cycles. Deposit
            // the whole tail across the seam, including the stereo delay.
            for i in start..start + RATE as usize / 8 {
                let value = phase.sin() * level * (1. - attack);
                pcm[i % count][0] += value * (1. - pan);
                pcm[(i + 13) % count][1] += value * (0.28 + pan);
                phase += step * (1. - 0.26 * attack);
                attack *= 0.982;
                level *= decay;
                if level < 1.0e-6 {
                    break;
                }
            }
        }
    }
    AudioClip::pcm(pcm, RATE)?.with_loop(0, count as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_is_continuous_stereo_and_fades_outside_the_reach() {
        let mut sound = Sound::new(false).unwrap();
        sound.prepare_stream().unwrap();
        let quiet = Ambience { rain: 0., wind: 0. };
        for gains in [[0.92, 0.], [0., 0.92]] {
            sound.stream(gains, 0.5).unwrap();
            let mut last = [0.; 2];
            let mut power = [0.; 2];
            for _ in 0..(8 * RATE as usize / BLOCK) {
                sound.update(quiet).unwrap();
                for &sample in sound.block.iter() {
                    for k in 0..2 {
                        assert!(sample[k].abs() < 0.95);
                        assert!((sample[k] - last[k]).abs() < 0.46);
                        power[k] += sample[k] * sample[k];
                    }
                    last = sample;
                }
            }
            assert!(power[0] > 1. && power[1] > power[0]);
            sound.stream([0.; 2], 0.).unwrap();
            for _ in 0..10 {
                sound.update(quiet).unwrap();
            }
            assert_eq!(sound.rms, 0.);
            assert_eq!(sound.faults(), 0);
        }
    }
}
