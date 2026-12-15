//! Resolve the full planted neighbourhood once, before region streaming.
//! Prototype indices refer to immutable meshes shared by both review worlds.
use super::{Prop, world::MAX_SCALE};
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

fn crown_range(a: f32, b: f32) -> f32 {
    2. * (a + b)
}

// For two valid crowns the interaction radius is at most 16 m. A search
// across the neighbouring bins includes trees on the other side of a seam.
#[derive(Default)]
struct Neighbours<'a> {
    bins: HashMap<[i32; 2], Vec<&'a Generated>>,
}

impl<'a> Neighbours<'a> {
    fn bin(xz: [f32; 2]) -> [i32; 2] {
        xz.map(|p| (p / crown_range(MAX_SCALE, MAX_SCALE)).floor() as i32)
    }

    fn add(&mut self, tree: &'a Generated) {
        self.bins.entry(Self::bin(tree.xz)).or_default().push(tree);
    }

    fn around(&self, xz: [f32; 2]) -> impl Iterator<Item = &'a Generated> + '_ {
        let [x, z] = Self::bin(xz);
        (z - 1..=z + 1)
            .flat_map(move |j| (x - 1..=x + 1).filter_map(move |i| self.bins.get(&[i, j])))
            .flatten()
            .copied()
    }
}

fn choose<'a>(
    item: &Generated,
    species: usize,
    nearby: impl IntoIterator<Item = &'a Generated>,
) -> (usize, f32) {
    let mut neighbours = 0;
    let [mut dx, mut dz] = [0f32; 2];
    for other in nearby {
        if item.id == other.id {
            continue;
        }
        let x = item.xz[0] - other.xz[0];
        let z = item.xz[1] - other.xz[1];
        let distance = x.hypot(z);
        let range = crown_range(item.scale, other.scale);
        if distance < range {
            neighbours += 1;
            // Only edges orient their shoots. A third neighbour already
            // establishes the forest preset, even in a very dense cluster.
            if neighbours == 3 {
                break;
            }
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
        let mut neighbours = Neighbours::default();
        for tree in (0..25)
            .flat_map(|i| map.generated([i % 5, i / 5]))
            .filter(|g| matches!(kind(g), Some(Prop::Fir | Prop::Tree)))
        {
            neighbours.add(tree);
        }
        let mut planted = HashMap::with_capacity(neighbours.bins.values().map(Vec::len).sum());
        for &g in neighbours.bins.values().flatten() {
            let sample = map
                .sample(g.xz)
                .ok_or_else(|| io::Error::other("tree outside biome map"))?;
            if let Some(species) = species(kind(g).unwrap(), &sample.dominant().id) {
                let (index, yaw) = choose(g, species, neighbours.around(g.xz));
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
        let mut trees = Neighbours::default();
        trees.add(&g);
        trees.add(&neighbour);
        let (edge, yaw) = choose(&g, 1, trees.around(g.xz));
        assert!(key(edge).1.starts_with("keyaki-edge-"));
        assert!(yaw.cos() < -0.99);
        assert_eq!(
            choose(&Generated { pinned: true, ..g }, 1, trees.around(g.xz)),
            (edge, g.yaw)
        );
        assert!(key(choose(&g, 1, [&g]).0).1.starts_with("keyaki-open-"));
        assert_eq!(species(Prop::Tree, "desert"), None);
        assert_eq!(species(Prop::Fir, "rocky"), Some(2));
    }
    #[test]
    fn indexed_neighbours_agree_with_a_full_scan_at_bin_edges() {
        let trees = [
            [-16.01, -0.01],
            [-0.02, -0.01], // just within range of the first tree
            [-16., 0.],
            [-16., 0.2],
            [0., 0.],
            [15.9, -15.9],
            [16.1, -16.1],
            [32.1, -16.1], // exactly at range
        ]
        .into_iter()
        .enumerate()
        .map(|(id, xz)| Generated {
            id: id as u64,
            rule: 0,
            pinned: false,
            xz,
            yaw: 0.23,
            scale: MAX_SCALE,
        })
        .collect::<Vec<_>>();
        let mut index = Neighbours::default();
        for tree in &trees {
            index.add(tree);
        }
        for tree in &trees {
            let selection = choose(tree, 0, index.around(tree.xz));
            assert_eq!(selection, choose(tree, 0, &trees));
        }
        let (i, yaw) = choose(&trees[0], 0, index.around(trees[0].xz));
        assert!(key(i).1.starts_with("sugi-forest-"));
        assert_eq!(yaw, trees[0].yaw);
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
