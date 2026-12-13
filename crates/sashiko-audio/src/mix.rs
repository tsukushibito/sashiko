//! Authoring data for bus routing, effects and player mix snapshots.
mod effects;
mod graph;
mod ramp;

use crate::{AudioError, BusId, Result};
pub use effects::Effect;
pub(crate) use graph::Mixer;
pub(crate) use ramp::Ramp;
use serde::{Deserialize, Serialize};

pub(crate) const MAX: usize = 32;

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

impl MixSnapshot {
    /// Resolve ancestor and descendant solo masks once on the control thread.
    pub(crate) fn gains(&self, parents: &[Option<BusId>]) -> Result<[f32; MAX]> {
        let count = parents.len();
        if self.0.len() != count || self.0.iter().any(|v| !(-96.0..=24.).contains(&v.db)) {
            return Err(AudioError::Invalid);
        }
        let mut live = [!self.0.iter().any(|l| l.solo); MAX];
        for i in 0..count {
            let mut node = Some(BusId(i));
            while let Some(BusId(j)) = node {
                if self.0[i].solo {
                    live[j] = true
                }
                if self.0[j].solo {
                    live[i] = true
                }
                node = parents[j];
            }
        }
        let mut gains = [0.; MAX];
        for (i, v) in self.0.iter().enumerate() {
            if live[i] && !v.mute {
                gains[i] = 10f32.powf(v.db / 20.)
            }
        }
        Ok(gains)
    }
}
