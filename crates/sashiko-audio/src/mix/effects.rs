//! Build each processor once and reuse its delay lines and envelopes.
use super::MAX;
use crate::{AudioError, BusId, Frame, RATE, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    LowPass(f32),
    HighPass(f32),
    Eq {
        hz: f32,
        db: f32,
    },
    Compressor {
        threshold: f32,
        ratio: f32,
    },
    Limiter(f32),
    Delay {
        seconds: f32,
        feedback: f32,
        wet: f32,
    },
    Reverb(f32),
    Duck {
        source: BusId,
        amount: f32,
    },
}
fn level(db: f32) -> f32 {
    10f32.powf(db / 20.)
}

pub(super) struct Unit {
    effect: Effect,
    low: Frame,
    slow: Frame,
    envelope: f32,
    alpha: f32,
    scale: f32,
    buffer: Vec<Frame>,
    cursor: usize,
}
impl Unit {
    pub(super) fn new(effect: Effect, buses: usize) -> Result<Self> {
        use Effect::*;
        let mut size = 0;
        let mut alpha = 1.;
        let mut scale = 1.;
        let norm = |x: f32| (0.0..=1.).contains(&x);
        let valid = match effect {
            LowPass(f) | HighPass(f) | Eq { hz: f, .. } => {
                alpha = 1. - (-std::f32::consts::TAU * f / RATE as f32).exp();
                if let Eq { db, .. } = effect {
                    if !(-60.0..=18.).contains(&db) {
                        return Err(AudioError::Invalid);
                    }
                    scale = level(db) - 1.;
                }
                (10.0..=23000.).contains(&f)
            }
            Compressor { threshold, ratio } => {
                threshold > 0. && norm(threshold) && (1.0..=100.).contains(&ratio)
            }
            Limiter(x) => x > 0. && norm(x),
            Duck { source, amount } => source.0 < buses && norm(amount),
            Reverb(wet) => {
                size = 2477;
                norm(wet)
            }
            Delay {
                seconds,
                feedback,
                wet,
            } => {
                size = (seconds * RATE as f32).round() as usize;
                size > 0
                    && size <= RATE as usize * 2
                    && norm(wet)
                    && (0.0..0.99).contains(&feedback)
            }
        };
        if !valid {
            return Err(AudioError::Invalid);
        }
        Ok(Self {
            effect,
            low: [0.; 2],
            slow: [0.; 2],
            envelope: 0.,
            alpha,
            scale,
            buffer: vec![[0.; 2]; size],
            cursor: 0,
        })
    }
    pub(super) fn apply(&mut self, mut x: Frame, meters: &[f32; MAX]) -> Frame {
        use Effect::*;
        match self.effect {
            LowPass(_) | HighPass(_) | Eq { .. } => {
                for (i, s) in x.iter_mut().enumerate() {
                    self.low[i] += self.alpha * (*s - self.low[i]);
                    self.slow[i] += self.alpha * 0.25 * (*s - self.slow[i]);
                    *s = match self.effect {
                        LowPass(_) => self.low[i],
                        HighPass(_) => *s - self.low[i],
                        _ => *s + (self.low[i] - self.slow[i]) * self.scale,
                    }
                }
            }
            Compressor { threshold, ratio } => {
                self.envelope = peak(x).max(self.envelope * 0.9996);
                if self.envelope > threshold {
                    x = x.map(|s| {
                        s * (threshold + (self.envelope - threshold) / ratio) / self.envelope
                    })
                }
            }
            Limiter(t) => x = x.map(|s| s.clamp(-t, t)),
            Duck { source, amount } => {
                let v = (meters[source.0] * 4.).min(1.);
                self.envelope +=
                    (v - self.envelope) * if v > self.envelope { 0.005 } else { 0.0002 };
                x = x.map(|s| s * (1. - amount * self.envelope))
            }
            Delay { wet, .. } | Reverb(wet) => {
                let mut echo = self.buffer[self.cursor];
                let feedback = if let Delay { feedback, .. } = self.effect {
                    feedback
                } else {
                    let tap = self.buffer[(self.cursor + 785) % self.buffer.len()];
                    echo = [
                        0.55 * echo[0] + 0.45 * tap[1],
                        0.55 * echo[1] + 0.45 * tap[0],
                    ];
                    0.8
                };
                self.buffer[self.cursor] = [x[0] + feedback * echo[0], x[1] + feedback * echo[1]];
                self.cursor = (self.cursor + 1) % self.buffer.len();
                for i in 0..2 {
                    x[i] = x[i] * (1. - wet) + echo[i] * wet
                }
            }
        };
        x
    }
}
pub(super) fn peak(x: Frame) -> f32 {
    x[0].abs().max(x[1].abs())
}
