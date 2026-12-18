//! Deterministic herbaceous plants. All geometry is in metres, Y up.
//! A design grows once. The same organs drive the mesh, atlas and shadow.
mod growth;
mod mesh;
mod parameter;
mod patch;

pub use growth::{HerbSkeleton, grow};
pub use mesh::{HerbAsset, Projection, build_asset};
pub use parameter::Parameter;

use crate::{Error, Vec3};
use serde::{Deserialize, Serialize};

use crate::Recipe;
pub use sashiko_vegetation::herb::{GENERATOR_VERSION, HerbKind, Tile};
impl Recipe for HerbKind {
    type Design = HerbDesign;
    fn design(self) -> Result<HerbDesign, Error> {
        let source = match self {
            Self::Grass => include_str!("../presets/grass.json"),
            Self::Fern => include_str!("../presets/fern.json"),
            Self::Sasa => include_str!("../presets/sasa.json"),
            Self::YellowFlower => include_str!("../presets/yellow-flower.json"),
            Self::BlueFlower => include_str!("../presets/blue-flower.json"),
        };
        let d: HerbDesign =
            serde_json::from_str(source).map_err(|_| Error::Invalid("bundled herb preset"))?;
        if d.herb != self {
            return Err(Error::Invalid("bundled herb kind"));
        }
        Ok(d)
    }
}

/// One editable recipe. Shape controls are expressed in metres or unit ratios.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HerbDesign {
    pub herb: HerbKind,
    pub seed: u64,
    /// Grow several clumps in one instanced prototype.
    #[serde(default)]
    pub patch: bool,
    pub height: f32,
    pub spread: f32,
    pub width: f32,
    pub shoots: u8,
    pub petals: u8,
    pub arch: f32,
    pub maturity: f32,
    pub senescence: f32,
    pub bloom: f32,
    pub twist: f32,
}
impl HerbDesign {
    pub fn preset(name: &str) -> Result<Self, Error> {
        HerbKind::ALL
            .into_iter()
            .find(|k| k.name() == name)
            .ok_or(Error::UnknownPreset)?
            .design()
    }
    pub fn validate(&self) -> Result<(), Error> {
        for p in Parameter::ALL {
            p.check(self.herb, p.read(self))?;
        }
        Ok(())
    }
}

use crate::cooked::herb::{Entry, key, uses_patch};
use std::io;
/// A valley variant must be grown with its assigned seed and layout.
pub fn catalog_entry(asset: &HerbAsset, variant: usize) -> io::Result<Entry> {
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
    let entry = Entry {
        key: key(kind, variant),
        seed: asset.seed(),
        radius: asset.radius,
        sizes,
    };
    entry.validate(kind, variant)?;
    Ok(entry)
}
