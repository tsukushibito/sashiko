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

/// Bump when the same recipe produces a different asset.
pub const GENERATOR_VERSION: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HerbKind {
    Grass,
    Fern,
    Sasa,
    YellowFlower,
    BlueFlower,
}

impl HerbKind {
    pub const ALL: [Self; 5] = [
        Self::Grass,
        Self::Fern,
        Self::Sasa,
        Self::YellowFlower,
        Self::BlueFlower,
    ];
    pub const fn name(self) -> &'static str {
        match self {
            Self::Grass => "grass",
            Self::Fern => "fern",
            Self::Sasa => "sasa",
            Self::YellowFlower => "yellow-flower",
            Self::BlueFlower => "blue-flower",
        }
    }
    /// Number of individual plants in the clustered preview.
    pub const fn clumps(self) -> usize {
        match self {
            Self::Grass => patch::GRASSES,
            Self::Fern => 3,
            Self::Sasa => 5,
            _ => 3,
        }
    }
    pub fn sway(self) -> f32 {
        match self {
            Self::Grass => 0.11,
            Self::Sasa => 0.06,
            Self::Fern => 0.04,
            _ => 0.08,
        }
    }
    pub const fn is_flower(self) -> bool {
        matches!(self, Self::YellowFlower | Self::BlueFlower)
    }
    /// Near, middle, far and opaque shadow triangle ceilings, per clump.
    pub const fn budgets(self) -> [usize; 4] {
        match self {
            Self::Grass => [80, 20, 4, 0],
            Self::Fern => [320, 64, 8, 24],
            Self::Sasa => [200, 48, 8, 16],
            Self::YellowFlower => [320, 60, 6, 0],
            Self::BlueFlower => [400, 80, 8, 0],
        }
    }

    pub const fn shoot_limit(self) -> u8 {
        match self {
            Self::Grass => 22,
            Self::Fern => 16,
            Self::Sasa => 6,
            Self::YellowFlower => 4,
            Self::BlueFlower => 6,
        }
    }
    const fn petals(self) -> [f32; 2] {
        match self {
            Self::BlueFlower => [3., 6.],
            Self::YellowFlower => [6., 18.],
            _ => [0., 0.],
        }
    }
    /// Geometry ceilings for several plants sharing one instance.
    pub fn patch_budgets(self) -> [usize; 4] {
        if self == Self::Grass {
            patch::LIMITS
        } else {
            self.budgets().map(|n| n * self.clumps())
        }
    }
    pub fn design(self) -> Result<HerbDesign, Error> {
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

/// Addressing shared by the procedural texture cooker and ribbon tessellator.
/// Each atlas is a 4x4 grid. Two double-height cells preserve fine fern detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Blade,
    Straw,
    Culm,
    Plume,
    Frond,
    PaleFrond,
    Bamboo,
    Young,
    Leaf,
    Stem,
    Ray,
    Blue,
    Gold,
    Pollen,
    Bud,
    DryLeaf,
    YellowHead,
    BlueHead,
    View(HerbKind, bool),
}

impl Tile {
    pub fn rect(self) -> [usize; 4] {
        let i = match self {
            Self::Blade | Self::Leaf => 0,
            Self::Straw | Self::DryLeaf => 1,
            Self::Culm | Self::Stem => 2,
            Self::Plume | Self::Ray => 3,
            Self::Frond | Self::Blue => 4,
            Self::PaleFrond | Self::Gold => 5,
            Self::Bamboo | Self::Pollen => 6,
            Self::Young | Self::Bud => 7,
            Self::YellowHead => 8,
            Self::BlueHead => 9,
            Self::View(k, s) => 10 + 2 * (k as usize % 3) + usize::from(s),
        };
        [
            i % 4,
            i / 4,
            1,
            if matches!(self, Self::Frond | Self::PaleFrond) {
                2
            } else {
                1
            },
        ]
    }
    pub fn uv(self, u: f32, t: f32) -> [f32; 2] {
        let [x, y, _, h] = self.rect();
        // A full tile stretched over a millimetre-wide stem requests extremely
        // coarse mips. Use the continuous core to keep stalks joined to flowers.
        let (u, t) = if matches!(self, Self::Culm | Self::Stem) {
            (0.5 + (u - 0.5) * 0.048, 0.09 + 0.82 * t)
        } else {
            (u, t)
        };
        [
            (x as f32 + 0.04 + u * 0.92) * 0.25,
            (y as f32 + h as f32 * (0.96 - 0.92 * t)) * 0.25,
        ]
    }
}
