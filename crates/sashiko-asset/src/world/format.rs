//! Serialized region records shared by the archive reader and offline writer.
use super::{Grid, habitat};
use crate::Digest;
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub version: u32,
    pub grid: Grid,
    pub biomes: Option<habitat::Profile>,
    pub pages: Option<Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routes: Option<Digest>,
    pub chunks: Vec<Chunk>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chunk {
    pub cell: [u16; 2],
    pub layer: Layer,
    pub bytes: usize,
    pub hash: Digest,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Terrain,
    Placements,
    Biomes,
    Scatter,
}

impl Layer {
    fn name(self) -> &'static str {
        match self {
            Self::Terrain => "terrain",
            Self::Placements => "placements",
            Self::Biomes => "biomes",
            Self::Scatter => "scatter",
        }
    }
}

impl Chunk {
    pub fn filename(&self) -> String {
        format!(
            "{}-{}-{}.bin",
            self.cell[0],
            self.cell[1],
            self.layer.name()
        )
    }
}
