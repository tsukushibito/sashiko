use serde::{Deserialize, Serialize};

/// The host applies these switches to its displayed view at a frame boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RenderLayers {
    pub hud: bool,
    pub collision: bool,
    pub velocity: bool,
    pub ai: bool,
}
impl Default for RenderLayers {
    fn default() -> Self {
        Self {
            hud: true,
            collision: false,
            velocity: false,
            ai: false,
        }
    }
}
