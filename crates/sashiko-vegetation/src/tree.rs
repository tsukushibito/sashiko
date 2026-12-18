//! Stable tree identities and geometry budgets used in the catalog.
use serde::{Deserialize, Serialize};
/// Bump when the same document produces a different asset.
pub const GENERATOR_VERSION: u32 = 7;

pub const SHADOW_TRIANGLES: usize = 512;
pub const TRIANGLE_BUDGETS: [usize; 3] = [10_000, 4_800, 1_600];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Habitat {
    Open,
    Edge,
    Forest,
}

impl Habitat {
    pub const ALL: [Self; 3] = [Self::Open, Self::Edge, Self::Forest];
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Edge => "edge",
            Self::Forest => "forest",
        }
    }
}

/// Built-in starting points for an editable design. This order is also
/// part of the cooked catalog. A custom design need not match a preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Sugi,
    Keyaki,
    Akamatsu,
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::Sugi, Self::Keyaki, Self::Akamatsu];

    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Sugi => "sugi",
            Self::Keyaki => "keyaki",
            Self::Akamatsu => "akamatsu",
        }
    }
}
/// The clearing is an exposed tree. Margin, closed canopy and crowded
/// stand follow progressively shorter live crowns. See the stand data in
/// docs/design/open-world-action.md for the calibration and its limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SugiStand {
    Clearing,
    Margin,
    Closed,
    Dense,
}

impl SugiStand {
    pub const ALL: [Self; 4] = [Self::Clearing, Self::Margin, Self::Closed, Self::Dense];

    pub fn name(self) -> &'static str {
        match self {
            Self::Clearing => "sugi-clearing",
            Self::Margin => "sugi-margin",
            Self::Closed => "sugi-closed",
            Self::Dense => "sugi-dense",
        }
    }

    pub fn habitat(self) -> Habitat {
        match self {
            Self::Clearing => Habitat::Open,
            Self::Margin => Habitat::Edge,
            Self::Closed | Self::Dense => Habitat::Forest,
        }
    }
}
