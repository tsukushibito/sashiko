//! Two overlapping grains. Search one offset for both channels to preserve stereo phase.
use super::*;
const HOP: u32 = 512;
#[derive(Default)]
pub(crate) struct Stretch {
    phase: u32,
    head: f64,
    previous: f64,
    started: bool,
}
impl AudioClip {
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
    fn fetch(&self, x: f64, looping: bool) -> Option<Frame> {
        let [a, b] = self.bounds(looping);
        let mut i = x.max(0.) as u64;
        if i >= b {
            i = if looping {
                a + (i - a) % (b - a)
            } else {
                b - 1
            }
        }
        self.sample(i)
    }
    // Windowed sinc. Keep the common one-to-one path exact.
    fn interp(&self, x: f64, step: f64, looping: bool) -> Option<Frame> {
        if step == 1. && x.fract() == 0. {
            return self.fetch(x, looping);
        }
        let mut dst = [0.; 2];
        let mut total = 0.;
        let cutoff = 1. / step.max(1.);
        for i in -7..=8 {
            let at = x.floor() + f64::from(i);
            let offset = std::f64::consts::PI * (at - x);
            let arg = offset * cutoff;
            let w = if arg.abs() < 1e-9 {
                1.
            } else {
                arg.sin() / arg
            } * (0.5 + 0.5 * (offset / 8.).cos());
            let s = self.fetch(at, looping)?;
            for ch in 0..2 {
                dst[ch] += s[ch] * w as f32
            }
            total += w;
        }
        Some(dst.map(|s| s / total as f32))
    }
}
impl Stretch {
    pub fn next(
        &mut self,
        c: &AudioClip,
        x: f64,
        speed: f64,
        pitch: f64,
        looping: bool,
    ) -> Option<Frame> {
        if (speed - pitch).abs() < 1e-9 {
            self.started = false;
            return c.interp(x, pitch, looping);
        }
        if !self.started {
            self.started = true;
            self.head = x;
            self.previous = x;
            self.phase = 0
        }
        if self.phase == HOP {
            self.phase = 0;
            self.previous = self.head;
            let mut best = f32::INFINITY;
            let mut start = x;
            // Coarse-to-fine waveform similarity with a small penalty for timing drift.
            for stride in [8, 1] {
                let center = start;
                for k in -24..=24 {
                    let pos = center + f64::from(k * stride) * pitch;
                    if pos < 0. {
                        continue;
                    }
                    let mut cost = ((pos - x).abs() * 0.000001) as f32;
                    for j in (0..128).step_by(8) {
                        let delta = f64::from(j) * pitch;
                        let a = c.fetch(self.previous + delta, looping)?;
                        let b = c.fetch(pos + delta, looping)?;
                        cost += (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
                    }
                    if cost < best {
                        best = cost;
                        start = pos;
                    }
                }
            }
            self.head = start;
        }
        let next = c.interp(self.head, pitch, looping)?;
        let prev = c.interp(self.previous, pitch, looping)?;
        let w = 0.5 - 0.5 * (std::f32::consts::PI * self.phase as f32 / HOP as f32).cos();
        self.phase += 1;
        self.head += pitch;
        self.previous += pitch;
        Some(std::array::from_fn(|i| prev[i] + (next[i] - prev[i]) * w))
    }
}
