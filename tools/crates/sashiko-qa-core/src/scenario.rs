use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Counts are in committed input ticks. Tick one is the first user action.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scenario {
    pub game: String,
    pub route: String,
    pub extent: [u32; 2],
    pub warmup: u32,
    pub frames: u32,
    pub checks: Vec<Check>,
    /// Inclusive, one-based frame numbers including warmup.
    pub save: Vec<[u32; 2]>,
    pub around: u32,
    /// Also retain the anomalous sample and its surrounding frames.
    pub save_events: bool,
    pub limit_mib: u32,
    pub actions: Vec<Action>,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            game: String::new(),
            route: String::new(),
            extent: [1920, 1080],
            warmup: 0,
            frames: 60,
            checks: Check::ALL.to_vec(),
            save: Vec::new(),
            around: 2,
            save_events: true,
            limit_mib: 1024,
            actions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Values,
    Identity,
    Motion,
    Shadow,
    History,
    Stability,
}

impl Check {
    pub const ALL: [Self; 6] = [
        Self::Values,
        Self::Identity,
        Self::Motion,
        Self::Shadow,
        Self::History,
        Self::Stability,
    ];
}

/// Absolute world-space camera, or return to the game's own view.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub eye: [f32; 3],
    pub forward: [f32; 3],
    #[serde(default)]
    pub cut: bool,
}

impl Camera {
    pub fn validate(self) -> Result<()> {
        if self
            .eye
            .into_iter()
            .chain(self.forward)
            .any(|x| !x.is_finite())
            || self.forward[0].hypot(self.forward[2]) < 1e-5
            || !self.forward[0]
                .hypot(self.forward[2])
                .hypot(self.forward[1])
                .is_finite()
        {
            return Err("expected a finite camera and nonvertical view direction".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Input { tick: u32, command: Value },
    Camera { tick: u32, pose: Option<Camera> },
    Track { tick: u32, object: Option<String> },
}

impl Action {
    pub fn tick(&self) -> u32 {
        match self {
            Self::Input { tick, .. } | Self::Camera { tick, .. } | Self::Track { tick, .. } => {
                *tick
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.tick() == 0 || self.tick() > MAX_TICKS {
            return Err("action tick outside the recording".into());
        }
        match self {
            Self::Track {
                object: Some(object),
                ..
            } if object.is_empty() || object.len() > 1024 => {
                return Err("invalid tracking target".into());
            }
            Self::Input { command, .. } => {
                if command.get("tick").is_some() {
                    return Err("schedule an input using the action tick".into());
                }
                use sashiko_inspect::input::Command;
                match serde_json::from_value::<Command>(command.clone())? {
                    Command::Devices
                    | Command::Bindings
                    | Command::Record
                    | Command::Stop
                    | Command::Replay { more: true, .. }
                    | Command::Replay { offset: 1.., .. } => {
                        return Err("not a replayable input action".into());
                    }
                    _ => (),
                }
            }
            Self::Camera {
                pose: Some(camera), ..
            } => camera.validate()?,
            _ => (),
        }
        Ok(())
    }
}

pub const MAX_TICKS: u32 = 30_000;
pub const MAX_ACTIONS: usize = 16_384;

impl Scenario {
    /// Preserve the clock and all inputs but only retain this interval,
    /// even if the original run exceeded its evidence budget.
    pub fn interval(&self, from: u32, frames: u32) -> Result<Self> {
        let mut next = self.clone();
        next.warmup = from.checked_sub(1).ok_or("from is one-based")?;
        next.frames = frames;
        next.save = vec![[from, next.end()]];
        next.save_events = false;
        next.validate()?;
        Ok(next)
    }
    pub fn end(&self) -> u32 {
        self.warmup.saturating_add(self.frames)
    }

    pub fn validate(&self) -> Result<()> {
        if self.game.is_empty()
            || self.route.is_empty()
            || self.checks.is_empty()
            || self.end() > MAX_TICKS
            || self.frames == 0
            || self.actions.len() > MAX_ACTIONS
            || self.save.len() > MAX_TICKS as usize
            || self
                .save
                .iter()
                .any(|&[a, b]| a == 0 || b < a || b > MAX_TICKS)
        {
            return Err("invalid scenario, check selection or frame range".into());
        }
        let [w, h] = self.extent;
        if w == 0 || h == 0 || w > 4096 || h > 4096 || self.around > 8 || self.limit_mib == 0 {
            return Err("invalid image dimensions, context or disk budget".into());
        }
        for action in &self.actions {
            action.validate()?;
        }
        if !self.actions.is_sorted_by_key(Action::tick) {
            return Err("actions must be in tick order".into());
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub scenario: Scenario,
    pub session: String,
    pub build: String,
    pub executable_sha256: String,
    pub assets_sha256: String,
    pub shaders_sha256: String,
    pub api: String,
    /// Geometry technique requested from a host. None selects its project default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub technique: Option<String>,
    /// View override for hosts with cooked material LODs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material_lod: Option<String>,
    /// Camera occlusion override for hosts supporting a two-pass prepass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occlusion: Option<String>,
    pub machine: Value,
}

/// A single reply never carries raw images. Use the reported evidence directory.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Capabilities,
    Status,
    Step {
        ticks: u32,
    },
    Resume,
    Pause,
    Input {
        command: Value,
    },
    Camera {
        pose: Option<Camera>,
    },
    Capture {
        frames: u32,
    },
    Recapture {
        from: u32,
        frames: u32,
    },
    Pick {
        pixel: [u32; 2],
    },
    Texel {
        view: String,
        pixel: [u32; 2],
    },
    Members {
        object: String,
        offset: usize,
        limit: usize,
    },
    Objects {
        prefix: String,
        lod: Option<u8>,
        offset: usize,
        limit: usize,
    },
    Preview {
        view: String,
        crop: Option<[u32; 4]>,
    },
    Track {
        object: Option<String>,
    },
    Close,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn actions_are_ordered_exclusive_and_replayable() {
        assert!(Scenario::default().validate().is_err());
        let mut s = Scenario {
            game: "test".into(),
            route: "walk".into(),
            ..Default::default()
        };
        s.actions.push(Action::Input {
            tick: 2,
            command: json!({"op":"input.key","key":"W","down":true}),
        });
        s.validate().unwrap();
        s.actions.push(Action::Camera {
            tick: 1,
            pose: None,
        });
        assert!(s.validate().is_err());
        s.actions.clear();
        for cmd in [
            json!({"op":"input.record"}),
            json!({"op":"input.motion","delta":[0,1],"tick":20}),
        ] {
            s.actions.push(Action::Input {
                tick: 3,
                command: cmd,
            });
            assert!(s.validate().is_err());
            s.actions.clear();
        }
        s.warmup = u32::MAX;
        assert!(s.validate().is_err());
    }
}
