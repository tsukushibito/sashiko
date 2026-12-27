//! Tree growth, branch skeletons and levels of detail.
mod growth;
mod light;
mod mesh;
pub mod pine;
mod preset;
mod stand;
pub mod woodland;

use crate::Recipe;
pub use growth::{grow, grow_with_cancel};
pub use mesh::{
    Level, SHADOW_TRIANGLES, STEM_V, TRIANGLE_BUDGETS, TreeAsset, TreeBuilder, TrunkCollider,
    build_asset, build_asset_with_shadow,
};
pub use preset::{
    Curve, GrowthConfig, GrowthEnvironment, LeafNormals, Obstacle, Simulation, SpeciesPreset,
    StemForm, limits,
};
pub use sashiko_vegetation::tree::{GENERATOR_VERSION, Habitat, Preset, SugiStand};

use crate::{Error, Vec3};
use serde::{Deserialize, Serialize};

/// A bud at the end of a yearly growth segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Bud {
    Growing,
    Dormant,
    Spent,
    Dead,
}

/// One internode. The root starts at the origin. All other starts are
/// the tip of an earlier segment and share its position exactly.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Segment {
    pub parent: Option<usize>,
    pub tip: Vec3,
    pub radius: f32,
    pub order: u8,
    pub year: u16,
    pub bud: Bud,
    pub exposure: f32,
    pub id: u64,
}

impl Segment {
    fn start(&self, segments: &[Segment]) -> Vec3 {
        self.parent.map_or(Vec3::ZERO, |i| segments[i].tip)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeSkeleton {
    segments: std::sync::Arc<[Segment]>,
    species: SpeciesPreset,
    config: GrowthConfig,
}

impl TreeSkeleton {
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }
    pub fn species(&self) -> &SpeciesPreset {
        &self.species
    }
    pub fn config(&self) -> GrowthConfig {
        self.config
    }
    /// Iterate over (base, segment) pairs in parent-before-child order.
    pub fn axes(&self) -> impl ExactSizeIterator<Item = (Vec3, &Segment)> {
        self.segments.iter().map(|s| (self.start(s), s))
    }

    fn start(&self, segment: &Segment) -> Vec3 {
        segment.start(&self.segments)
    }
}

/// One saved design shared between the editor and batch generation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Design {
    pub version: u32,
    pub species: SpeciesPreset,
    pub environment: GrowthEnvironment,
    pub growth: GrowthConfig,
}

impl Design {
    /// Load an editable embedded [preset](Preset) by its configuration key.
    pub fn preset(name: &str) -> Result<Self, Error> {
        if let Some(stand) = SugiStand::ALL.into_iter().find(|s| s.name() == name) {
            return stand.design();
        }
        Preset::find(name).ok_or(Error::UnknownPreset)?.design()
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.version != 1 {
            return Err(Error::Invalid("version"));
        }
        self.species.validate()?;
        self.environment.validate()?;
        self.growth.validate()
    }
}

impl Recipe for crate::cooked::tree::PrototypeId {
    type Design = Design;
    fn design(self) -> Result<Design, Error> {
        let mut d = match self.stand() {
            Some(stand) => stand.design()?,
            None => self.species().design()?,
        };
        d.environment.habitat = self.habitat();
        d.growth.seed = self.seed();
        Ok(d)
    }
}

#[cfg(test)]
mod recipes {
    use super::*;
    #[test]
    fn stand_recipes_select_the_assigned_variant_seed() {
        for stand in SugiStand::ALL {
            for (variant, seed) in crate::cooked::SEEDS.into_iter().enumerate() {
                let id = crate::cooked::tree::PrototypeId::cedar(stand, variant);
                let mut d = Design::preset(stand.name()).unwrap();
                d.growth.seed = seed;
                assert_eq!(id.design().unwrap(), d);
            }
        }
    }
}
