//! Topological compilation and mixing in signal-flow order.
use super::{
    MAX, MixGraph, Ramp,
    effects::{Unit, peak},
};
use crate::{AudioError, BusId, Frame, Result};

struct Node {
    bus: usize,
    targets: Vec<(BusId, f32)>,
    effects: Vec<Unit>,
}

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
            nodes.push(Node {
                bus: i,
                targets: std::mem::take(&mut routes[i]),
                effects: units,
            })
        }
        Ok(Self {
            nodes,
            gains: [Ramp::new(1.); MAX],
            peaks: [0.; MAX],
        })
    }
    pub fn process(&mut self, buf: &mut [Frame; MAX]) -> Frame {
        for node in &mut self.nodes {
            let i = node.bus;
            let mut s = buf[i];
            for u in &mut node.effects {
                s = u.apply(s, &self.peaks)
            }
            let g = self.gains[i].tick();
            s = s.map(|x| (x * g).clamp(-32., 32.));
            buf[i] = s;
            self.peaks[i] = peak(s).max(self.peaks[i] * 0.9998);
            for &(to, send) in &node.targets {
                for ch in 0..2 {
                    buf[to.0][ch] += s[ch] * send
                }
            }
        }
        buf[0].map(|v| v.clamp(-1., 1.))
    }
}
