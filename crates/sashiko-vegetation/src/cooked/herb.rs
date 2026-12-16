//! The game and offline tool agree on fixed model names and bounded sizes.
//! No file name supplied by a cooked asset is used to open another asset.
use super::{SEEDS, VARIANTS};
use crate::herb::{GENERATOR_VERSION, HerbAsset, HerbKind};
use serde::{Deserialize, Serialize};
use std::io;

pub const COUNT: usize = HerbKind::ALL.len() * VARIANTS;
pub const FLOWER_START: usize = HerbKind::YellowFlower as usize * VARIANTS;
pub const MAPS: [&str; 4] = [
    "understory",
    "understory-detail",
    "wildflowers",
    "wildflowers-detail",
];
pub const UNDERSTORY: [&str; 2] = [MAPS[0], MAPS[1]];
pub const WILDFLOWERS: [&str; 2] = [MAPS[2], MAPS[3]];

/// Valley bounds include wind displacement. Authoring individual plants and
/// previews of other patches do not have this restriction.
pub const RADIUS_M: [f32; 2] = [0.01, 5.0];

pub const fn uses_patch(kind: HerbKind) -> bool {
    !kind.is_flower()
}

pub fn limits(kind: HerbKind) -> [usize; 4] {
    if uses_patch(kind) {
        kind.patch_budgets()
    } else {
        kind.budgets()
    }
}

fn key(kind: HerbKind, variant: usize) -> String {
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
    /// A valley variant must be grown with its assigned seed and layout.
    pub fn new(asset: &HerbAsset, variant: usize) -> io::Result<Self> {
        let kind = asset.kind();
        if asset.is_patch() != uses_patch(kind) {
            let required = if uses_patch(kind) {
                "a patch"
            } else {
                "a single plant"
            };
            return Err(io::Error::other(format!(
                "{} seed {} requires {required} in the valley",
                kind.name(),
                asset.seed()
            )));
        }
        let mut sizes = [[0; 2]; 4];
        for (size, mesh) in sizes.iter_mut().zip(asset.lods.iter().chain(&asset.shadow)) {
            *size = [mesh.vertices.len(), mesh.indices.len()];
        }
        let entry = Self {
            key: key(kind, variant),
            seed: asset.seed(),
            radius: asset.radius,
            sizes,
        };
        entry.validate(kind, variant)?;
        Ok(entry)
    }

    fn validate(&self, kind: HerbKind, variant: usize) -> io::Result<()> {
        let name = kind.name();
        let seed = self.seed;
        let Some(&expected) = SEEDS.get(variant) else {
            return Err(io::Error::other(format!(
                "{name} seed {seed} has valley variant {variant} outside 0..{VARIANTS}"
            )));
        };
        if seed != expected {
            return Err(io::Error::other(format!(
                "{name} seed {seed} does not match valley variant {variant} (seed {expected})"
            )));
        }
        let [min, max] = RADIUS_M;
        if !(min..=max).contains(&self.radius) {
            return Err(io::Error::other(format!(
                "{name} seed {seed} has radius {} m outside the valley range {min} to {max} m",
                self.radius
            )));
        }
        for (level, ([v, i], budget)) in self.sizes.into_iter().zip(limits(kind)).enumerate() {
            let min = if budget == 0 { 0 } else { 3 };
            let allowed = min..=3 * budget;
            if !allowed.contains(&v) || !allowed.contains(&i) || i % 3 != 0 {
                return Err(io::Error::other(format!(
                    "{name} seed {seed} mesh {level} has {v} vertices and {i} indices for a budget of {budget} triangles"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: u32,
    pub prototypes: Vec<Entry>,
}

impl Catalog {
    /// Check external data before using its names, bounds and buffer sizes.
    pub fn validate(&self) -> io::Result<()> {
        if self.version != GENERATOR_VERSION || self.prototypes.len() != COUNT {
            return Err(io::Error::other("unsupported herb catalog"));
        }
        for (index, entry) in self.prototypes.iter().enumerate() {
            let kind = HerbKind::ALL[index / VARIANTS];
            let variant = index % VARIANTS;
            let expected = key(kind, variant);
            if entry.key != expected {
                return Err(io::Error::other(format!(
                    "expected {expected} at herb entry {index}"
                )));
            }
            entry.validate(kind, variant)?;
        }
        Ok(())
    }
}
