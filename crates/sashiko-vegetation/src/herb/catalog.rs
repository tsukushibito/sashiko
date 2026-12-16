//! The game and offline tool agree on fixed model names and bounded sizes.
//! No file name supplied by a cooked asset is used to open another asset.
use super::{HerbAsset, HerbKind};
use serde::{Deserialize, Serialize};
use std::io;

pub const VERSION: u32 = 3;
pub fn limits(kind: HerbKind) -> [usize; 4] {
    if kind.is_flower() {
        kind.budgets()
    } else {
        kind.patch_budgets()
    }
}
pub const VARIANTS: usize = 4;
pub const COUNT: usize = HerbKind::ALL.len() * VARIANTS;
pub const MAPS: [&str; 4] = [
    "understory",
    "understory-detail",
    "wildflowers",
    "wildflowers-detail",
];
pub const UNDERSTORY: [&str; 2] = [MAPS[0], MAPS[1]];
pub const WILDFLOWERS: [&str; 2] = [MAPS[2], MAPS[3]];
pub const SEED: u64 = 42;
pub fn key(kind: HerbKind, variant: usize) -> String {
    format!("herb-{}-{variant}", kind.name())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub key: String,
    pub seed: u64,
    pub radius: f32,
    /// Number of vertices and indices, clear shadow slot for non-casters.
    pub sizes: [[usize; 2]; 4],
}
impl Entry {
    pub fn new(asset: &HerbAsset, variant: usize) -> Self {
        let mut sizes = [[0; 2]; 4];
        for (size, mesh) in sizes.iter_mut().zip(asset.lods.iter().chain(&asset.shadow)) {
            *size = [mesh.vertices.len(), mesh.indices.len()];
        }
        Self {
            key: key(asset.kind, variant),
            seed: SEED + variant as u64,
            radius: asset.radius,
            sizes,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: u32,
    pub prototypes: Vec<Entry>,
}
impl Catalog {
    pub fn validate(&self) -> io::Result<()> {
        if self.version != VERSION || self.prototypes.len() != COUNT {
            return Err(io::Error::other("unsupported herb catalog"));
        }
        for (index, entry) in self.prototypes.iter().enumerate() {
            let kind = HerbKind::ALL[index / VARIANTS];
            let variant = index % VARIANTS;
            let sizes_ok = entry
                .sizes
                .into_iter()
                .zip(limits(kind))
                .all(|([v, i], budget)| {
                    if budget == 0 {
                        v == 0 && i == 0
                    } else {
                        (3..=budget * 3).contains(&i) && i % 3 == 0 && (3..=3 * budget).contains(&v)
                    }
                });
            if entry.key != key(kind, variant)
                || entry.seed != SEED + variant as u64
                || !(0.01..=5.).contains(&entry.radius)
                || !sizes_ok
            {
                return Err(io::Error::other(format!("invalid herb entry {index}")));
            }
        }
        Ok(())
    }
}

pub const FLOWER_START: usize = HerbKind::YellowFlower as usize * VARIANTS;
