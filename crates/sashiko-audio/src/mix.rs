//! Routes are compiled once in dependency order. DSP instances retain their own state.
use super::*;
pub(crate) const MAX: usize = 32;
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
#[derive(Clone, Serialize, Deserialize)]
pub struct Bus {
    pub name: String,
    pub parent: Option<BusId>,
    pub sends: Vec<(BusId, f32)>,
    pub effects: Vec<Effect>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct MixGraph(pub Vec<Bus>);
impl Default for MixGraph {
    fn default() -> Self {
        Self(
            [
                "Master", "Music", "Effects", "Gameplay", "Warning", "Voice", "UI", "Ambience",
            ]
            .iter()
            .enumerate()
            .map(|(i, name)| Bus {
                name: name.to_string(),
                parent: if i == 0 {
                    None
                } else if i == 3 || i == 4 {
                    Some(BusId::EFFECTS)
                } else {
                    Some(BusId::MASTER)
                },
                sends: vec![],
                effects: vec![],
            })
            .collect(),
        )
    }
}
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Level {
    pub db: f32,
    pub mute: bool,
    pub solo: bool,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct MixSnapshot(pub Vec<Level>);
struct Unit {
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
    fn new(effect: Effect, buses: usize) -> Result<Self> {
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
    fn apply(&mut self, mut x: Frame, meters: &[f32; MAX]) -> Frame {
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
fn peak(x: Frame) -> f32 {
    x[0].abs().max(x[1].abs())
}
type Node = (usize, Vec<(BusId, f32)>, Vec<Unit>);
pub(crate) struct Mixer {
    nodes: Vec<Node>,
    pub gains: [Ramp; MAX],
    pub peaks: [f32; MAX],
}
impl Mixer {
    pub fn build(graph: &MixGraph) -> Result<Self> {
        let count = graph.0.len();
        if !(8..=MAX).contains(&count) {
            return Err(AudioError::Invalid);
        }
        let mut pending = [0; MAX];
        let mut routes = Vec::new();
        for (i, b) in graph.0.iter().enumerate() {
            if (i == 0) != b.parent.is_none() || b.sends.len() > MAX || b.effects.len() > 8 {
                return Err(AudioError::Invalid);
            }
            let mut targets = b.sends.clone();
            if let Some(parent) = b.parent {
                targets.push((parent, 1.))
            }
            for &(to, gain) in &targets {
                if to.0 >= count || !(0.0..=1.).contains(&gain) {
                    return Err(AudioError::Invalid);
                }
                pending[to.0] += 1;
            }
            routes.push(targets);
        }
        let mut nodes = Vec::new();
        for _ in 0..count {
            let i = pending[..count]
                .iter()
                .position(|&n| n == 0)
                .ok_or(AudioError::Invalid)?;
            pending[i] = -1;
            for &(to, _) in &routes[i] {
                pending[to.0] -= 1
            }
            let units = graph.0[i]
                .effects
                .iter()
                .map(|&e| Unit::new(e, count))
                .collect::<Result<Vec<_>>>()?;
            nodes.push((i, std::mem::take(&mut routes[i]), units))
        }
        Ok(Self {
            nodes,
            gains: [Ramp::new(1.); MAX],
            peaks: [0.; MAX],
        })
    }
    pub fn process(&mut self, buf: &mut [Frame; MAX]) -> Frame {
        for (i, targets, units) in &mut self.nodes {
            let mut s = buf[*i];
            for u in units {
                s = u.apply(s, &self.peaks)
            }
            let g = self.gains[*i].tick();
            s = s.map(|x| (x * g).clamp(-32., 32.));
            buf[*i] = s;
            self.peaks[*i] = peak(s).max(self.peaks[*i] * 0.9998);
            for &(to, send) in targets.iter() {
                for ch in 0..2 {
                    buf[to.0][ch] += s[ch] * send
                }
            }
        }
        buf[0].map(|v| v.clamp(-1., 1.))
    }
}
