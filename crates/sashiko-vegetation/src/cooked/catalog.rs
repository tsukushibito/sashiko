//! Stable, dense prototype order used by the cooker and game.
use super::super::{GENERATOR_VERSION, Habitat, Preset, TRIANGLE_BUDGETS};
use serde::{Deserialize, Serialize};
use std::io;

pub const VARIANTS: usize = 4;
pub const COUNT: usize = Preset::ALL.len() * Habitat::ALL.len() * VARIANTS;
pub const PARTS: [&str; 2] = ["wood", "leaves"];
const FIRST_SEED: u64 = 42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrototypeId(usize);

impl PrototypeId {
    pub fn all() -> impl ExactSizeIterator<Item = Self> {
        (0..COUNT).map(Self)
    }

    /// Variants are numbered from zero and must be below [VARIANTS].
    pub const fn new(species: Preset, habitat: Habitat, variant: usize) -> Self {
        assert!(variant < VARIANTS);
        Self((species as usize * Habitat::ALL.len() + habitat as usize) * VARIANTS + variant)
    }

    pub fn index(self) -> usize {
        self.0
    }

    pub fn species(self) -> Preset {
        Preset::ALL[self.0 / (Habitat::ALL.len() * VARIANTS)]
    }

    pub fn habitat(self) -> Habitat {
        Habitat::ALL[(self.0 / VARIANTS) % Habitat::ALL.len()]
    }

    pub fn seed(self) -> u64 {
        FIRST_SEED + (self.0 % VARIANTS) as u64
    }

    pub fn key(self) -> String {
        format!(
            "{}-{}-{}",
            self.species().name(),
            self.habitat().name(),
            self.0 % VARIANTS
        )
    }
}

#[derive(Serialize, Deserialize)]
pub struct CatalogEntry {
    pub key: String,
    pub seed: u64,
    pub radius: f32,
    pub triangles: [usize; TRIANGLE_BUDGETS.len()],
}

#[derive(Serialize, Deserialize)]
pub struct Catalog {
    pub version: u32,
    pub prototypes: Vec<CatalogEntry>,
}

impl Catalog {
    /// Check the same contract before export and at the file import boundary.
    pub fn radii(&self) -> io::Result<[f32; COUNT]> {
        if self.version != GENERATOR_VERSION || self.prototypes.len() != COUNT {
            return Err(io::Error::other("unsupported tree catalog"));
        }
        let mut radii = [0.; COUNT];
        for (id, p) in PrototypeId::all().zip(&self.prototypes) {
            if p.key != id.key()
                || p.seed != id.seed()
                || !(0.001..=0.35).contains(&p.radius)
                || p.triangles
                    .into_iter()
                    .zip(TRIANGLE_BUDGETS)
                    .any(|(n, max)| !(PARTS.len()..=max).contains(&n))
            {
                return Err(io::Error::other(format!(
                    "invalid tree prototype {}",
                    id.index()
                )));
            }
            radii[id.index()] = p.radius;
        }
        Ok(radii)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cooked::TreeMap;

    #[test]
    fn prototype_order_roundtrips_and_matches_the_trusted_package_schema() {
        for (i, layer) in TreeMap::ALL.into_iter().enumerate() {
            assert_eq!(layer as usize, i, "studio upload order");
        }
        for species in Preset::ALL {
            for habitat in Habitat::ALL {
                for variant in 0..VARIANTS {
                    let id = PrototypeId::new(species, habitat, variant);
                    assert_eq!(id.species(), species);
                    assert_eq!(id.habitat(), habitat);
                    assert_eq!(id.seed(), FIRST_SEED + variant as u64);
                }
            }
        }
        // Python packaging must decide which files are safe to include before
        // reading any generated data, even without a Rust executable installed.
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../catalog.json")).unwrap();
        assert_eq!(
            schema,
            serde_json::json!({
                "version": GENERATOR_VERSION,
                "species": Preset::ALL.map(Preset::name),
                "habitats": Habitat::ALL.map(Habitat::name),
                "seeds": (0..VARIANTS).map(|i| FIRST_SEED + i as u64).collect::<Vec<_>>(),
                "parts": PARTS,
                "stride": super::super::STRIDE,
                "triangles": TRIANGLE_BUDGETS,
                "maps": TreeMap::ALL.map(TreeMap::suffix)
            })
        );
    }
}
