//! Resolve the full planted neighbourhood once, before region streaming.
//! Prototype indices refer to immutable meshes shared by both review worlds.
use super::Prop;
use sashiko::asset::world::{BiomeMap, Generated};
use serde::Deserialize;
use std::{collections::HashMap, fs, io, path::Path};

pub(crate) const SPECIES: [&str; 3] = ["sugi", "keyaki", "akamatsu"];
const HABITATS: [&str; 3] = ["open", "edge", "forest"];
const VARIANTS: usize = 4;
pub(crate) const COUNT: usize = SPECIES.len() * HABITATS.len() * VARIANTS;
pub(crate) const AUTHORED_FIR: usize = 0;

pub(crate) fn key(i: usize) -> (&'static str, String) {
    let species = SPECIES[i / (VARIANTS * HABITATS.len())];
    let habitat = HABITATS[(i / VARIANTS) % HABITATS.len()];
    (species, format!("{species}-{habitat}-{}", i % VARIANTS))
}

pub(super) use sashiko_vegetation::GENERATOR_VERSION as CATALOG_VERSION;

#[derive(Deserialize)]
struct Catalog {
    version: u32,
    prototypes: Vec<Prototype>,
}
#[derive(Deserialize)]
struct Prototype {
    key: String,
    radius: f32,
}
impl Catalog {
    fn parse(bytes: &[u8]) -> io::Result<[f32; COUNT]> {
        let catalog: Self = serde_json::from_slice(bytes)?;
        if catalog.version != CATALOG_VERSION || catalog.prototypes.len() != COUNT {
            return Err(io::Error::other("unsupported tree catalog"));
        }
        let mut radii = [0.; COUNT];
        for (i, p) in catalog.prototypes.into_iter().enumerate() {
            if p.key != key(i).1 || !(0.001..=0.35).contains(&p.radius) {
                return Err(io::Error::other(format!("invalid tree prototype {i}")));
            }
            radii[i] = p.radius;
        }
        Ok(radii)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tree {
    pub index: usize,
    pub yaw: f32,
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Forest {
    pub authored_radius: f32,
    planted: HashMap<u64, Tree>,
}

fn species(prop: Prop, biome: &str) -> Option<usize> {
    match (prop, biome) {
        (Prop::Fir, "rocky" | "grassland") => Some(2),
        (Prop::Fir, _) => Some(0),
        (Prop::Tree, "desert") => None, // keep the quiver tree
        (Prop::Tree, _) => Some(1),
        _ => None,
    }
}

fn choose(item: &Generated, species: usize, nearby: &[&Generated]) -> (usize, f32) {
    let mut neighbours = 0;
    let [mut dx, mut dz] = [0f32; 2];
    for other in nearby {
        if item.id == other.id {
            continue;
        }
        let x = item.xz[0] - other.xz[0];
        let z = item.xz[1] - other.xz[1];
        let distance = x.hypot(z);
        let range = 2. * (item.scale + other.scale);
        if distance < range {
            neighbours += 1;
            let weight = (1. - distance / range) / distance.max(0.1);
            dx += x * weight;
            dz += z * weight;
        }
    }
    let habitat = match neighbours {
        0 => 0,
        1..=2 => 1,
        _ => 2,
    };
    // +X is the open side of a forest-edge prototype. Never rotate a pin.
    let yaw = if !item.pinned && habitat == 1 && dx.hypot(dz) > 0.001 {
        dz.atan2(dx)
    } else {
        item.yaw
    };
    let variant = ((item.id ^ (item.id >> 32)) as usize) % VARIANTS;
    (
        (species * HABITATS.len() + habitat) * VARIANTS + variant,
        yaw,
    )
}

impl Forest {
    pub fn load(map: &BiomeMap, assets: &Path) -> io::Result<Self> {
        let path = assets.join("trees.json");
        if path.metadata()?.len() > 65536 {
            return Err(io::Error::other("oversize tree catalog"));
        }
        let radii = Catalog::parse(&fs::read(path)?)?;
        let kind = |g: &Generated| Prop::from_asset(&map.rules()[g.rule as usize].asset);
        // Landscape::check bounds the entire set to 25 * PROP_LIMIT.
        let trees = (0..25)
            .flat_map(|i| map.generated([i % 5, i / 5]))
            .filter(|g| matches!(kind(g), Some(Prop::Fir | Prop::Tree)))
            .collect::<Vec<_>>();
        let mut planted = HashMap::with_capacity(trees.len());
        for &g in &trees {
            let sample = map
                .sample(g.xz)
                .ok_or_else(|| io::Error::other("tree outside biome map"))?;
            if let Some(species) = species(kind(g).unwrap(), &sample.dominant().id) {
                let (index, yaw) = choose(g, species, &trees);
                planted.insert(
                    g.id,
                    Tree {
                        index,
                        yaw,
                        radius: radii[index],
                    },
                );
            }
        }
        Ok(Self {
            authored_radius: radii[AUTHORED_FIR],
            planted,
        })
    }
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn required(&self) -> impl Iterator<Item = usize> + '_ {
        self.planted.values().map(|t| t.index)
    }

    pub fn tree(&self, id: u64) -> Option<Tree> {
        self.planted.get(&id).copied()
    }
}

#[cfg(test)]
pub(super) fn sample_prototypes() -> Vec<serde_json::Value> {
    (0..COUNT)
        .map(|i| serde_json::json!({"key":key(i).1,"radius":0.04}))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_cell_crowns_select_the_edge_but_do_not_turn_pins() {
        let g = Generated {
            id: 12,
            rule: 0,
            pinned: false,
            xz: [-51., 1.],
            yaw: 0.3,
            scale: 2.,
        };
        let neighbour = Generated {
            id: 19,
            xz: [-45., 1.],
            ..g
        };
        let trees = [&g, &neighbour];
        let (edge, yaw) = choose(&g, 1, &trees);
        assert!(key(edge).1.starts_with("keyaki-edge-"));
        assert!(yaw.cos() < -0.99);
        assert_eq!(
            choose(&Generated { pinned: true, ..g }, 1, &trees),
            (edge, g.yaw)
        );
        assert!(key(choose(&g, 1, &[&g]).0).1.starts_with("keyaki-open-"));
        assert_eq!(species(Prop::Tree, "desert"), None);
        assert_eq!(species(Prop::Fir, "rocky"), Some(2));
    }
    #[test]
    fn wrong_order_and_bad_colliders_fail_at_load() {
        let mut rows = sample_prototypes();
        let parse = |rows: &[serde_json::Value]| {
            Catalog::parse(
                &serde_json::to_vec(
                    &serde_json::json!({"version":CATALOG_VERSION,"prototypes":rows}),
                )
                .unwrap(),
            )
        };
        assert!(parse(&rows).is_ok());
        rows.swap(0, 1);
        assert!(parse(&rows).is_err());
        rows.swap(0, 1);
        rows[5]["radius"] = serde_json::json!(0.);
        assert!(parse(&rows).is_err());
    }
}
