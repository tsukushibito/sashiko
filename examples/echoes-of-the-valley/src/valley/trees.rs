//! Resolve the full planted neighbourhood once, before region streaming.
//! Prototype indices refer to immutable meshes shared by both review worlds.
use super::{Prop, world::MAX_SCALE};
use sashiko::asset::world::{BiomeMap, Generated};
use sashiko::vegetation::{
    cooked::{
        VARIANTS,
        tree::{Catalog, PrototypeId, STAND_SCALE},
    },
    tree::{Habitat, Preset, SugiStand},
};
use std::{collections::HashMap, fs, io, path::Path};

#[cfg(any(all(windows, feature = "desktop"), all(test, feature = "review-cli")))]
mod ground;

pub(crate) const AUTHORED_FIR: PrototypeId = PrototypeId::new(Preset::Sugi, Habitat::Open, 0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tree {
    pub prototype: PrototypeId,
    pub yaw: f32,
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Forest {
    pub authored_radius: f32,
    planted: HashMap<u64, Tree>,
    /// Local canopy influence and stem exclusion for sites in this revision.
    #[cfg(any(all(windows, feature = "desktop"), all(test, feature = "review-cli")))]
    shade: HashMap<u64, f32>,
}

fn species(prop: Prop, biome: &str) -> Option<Preset> {
    match (prop, biome) {
        (Prop::Fir, "rocky" | "grassland") => Some(Preset::Akamatsu),
        (Prop::Fir, _) => Some(Preset::Sugi),
        (Prop::Tree, "desert") => None, // keep the quiver tree
        (Prop::Tree, _) => Some(Preset::Keyaki),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Planting {
    Standard(Preset),
    Cedar,
}

const PLOT_RADIUS: f32 = 10.;
const BIN: f32 = 4. * MAX_SCALE;
const _: () = assert!(PLOT_RADIUS <= BIN);

/// Normalize the local density to the average size of a reference stand.
/// Equal relative spacing corresponds to equal density times height squared.
/// Scatter scale represents height variation before selecting a prototype.
fn stand(stems: usize, sum_scale: f32) -> SugiStand {
    let per_ha = stems as f32 * 10_000. / (std::f32::consts::PI * PLOT_RADIUS.powi(2));
    let relative_height = sum_scale / (STAND_SCALE * stems as f32);
    match per_ha * relative_height.powi(2) {
        n if n < 220. => SugiStand::Clearing,
        n if n < 740. => SugiStand::Margin,
        n if n < 1350. => SugiStand::Closed,
        _ => SugiStand::Dense,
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
        xz.map(|p| (p / BIN).floor() as i32)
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
    planting: Planting,
    nearby: impl IntoIterator<Item = &'a Generated>,
) -> (PrototypeId, f32) {
    let mut neighbours = 0;
    let mut sum_scale = item.scale;
    let [mut dx, mut dz] = [0f32; 2];
    for other in nearby {
        if item.id == other.id {
            continue;
        }
        let x = item.xz[0] - other.xz[0];
        let z = item.xz[1] - other.xz[1];
        let range = match planting {
            Planting::Standard(_) => crown_range(item.scale, other.scale),
            Planting::Cedar => PLOT_RADIUS,
        };
        let distance2 = x * x + z * z;
        if distance2 < range * range {
            neighbours += 1;
            // A third neighbour decides the standard habitat. A cedar
            // stand needs all stems in the plot, including across seams.
            if neighbours == 3 && matches!(planting, Planting::Standard(_)) {
                break;
            }
            sum_scale += other.scale;
            let distance = distance2.sqrt();
            let weight = (1. - distance / range) / distance.max(0.1);
            dx += x * weight;
            dz += z * weight;
        }
    }
    let variant = ((item.id ^ (item.id >> 32)) as usize) % VARIANTS;
    let prototype = match planting {
        Planting::Cedar => PrototypeId::cedar(stand(neighbours + 1, sum_scale), variant),
        Planting::Standard(species) => {
            let habitat = match neighbours {
                0 => Habitat::Open,
                1..=2 => Habitat::Edge,
                _ => Habitat::Forest,
            };
            PrototypeId::new(species, habitat, variant)
        }
    };
    // +X is the open side of a forest-edge prototype. Never rotate a pin.
    let yaw = if !item.pinned && prototype.habitat() == Habitat::Edge && dx.hypot(dz) > 0.001 {
        dz.atan2(dx)
    } else {
        item.yaw
    };
    (prototype, yaw)
}

impl Forest {
    pub fn load(map: &BiomeMap, assets: &Path) -> io::Result<Self> {
        let path = assets.join("trees.json");
        if path.metadata()?.len() > 65536 {
            return Err(io::Error::other("oversize tree catalog"));
        }
        let catalog: Catalog = serde_json::from_slice(&fs::read(path)?)?;
        let radii = catalog.radii()?;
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
            let rule = &map.rules()[g.rule as usize];
            // Named plantings keep their species through biome blends.
            let planting = match rule.asset.as_str() {
                "sugi" => Some(Planting::Cedar),
                "sapling" => Some(Planting::Standard(Preset::Sugi)),
                _ => {
                    let sample = map
                        .sample(g.xz)
                        .ok_or_else(|| io::Error::other("tree outside biome map"))?;
                    species(kind(g).unwrap(), &sample.dominant().id).map(Planting::Standard)
                }
            };
            if let Some(planting) = planting {
                // The inventory plot is for canopy trees, not regeneration.
                let nearby = neighbours
                    .around(g.xz)
                    .filter(|other| map.rules()[other.rule as usize].asset != "sapling");
                let (prototype, yaw) = choose(g, planting, nearby);
                planted.insert(
                    g.id,
                    Tree {
                        prototype,
                        yaw,
                        radius: radii[prototype.index()],
                    },
                );
            }
        }
        Ok(Self {
            authored_radius: radii[AUTHORED_FIR.index()],
            planted,
            #[cfg(any(all(windows, feature = "desktop"), all(test, feature = "review-cli")))]
            shade: ground::shade(map, &neighbours),
        })
    }
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn required(&self) -> impl Iterator<Item = PrototypeId> + '_ {
        self.planted.values().map(|t| t.prototype)
    }

    pub fn tree(&self, id: u64) -> Option<Tree> {
        self.planted.get(&id).copied()
    }
}

#[cfg(test)]
pub(super) fn sample_catalog() -> Catalog {
    Catalog {
        version: sashiko::vegetation::tree::GENERATOR_VERSION,
        prototypes: PrototypeId::all()
            .map(|id| sashiko::vegetation::cooked::tree::Entry {
                key: id.key(),
                seed: id.seed(),
                radius: 0.04,
                triangles: [2; 3],
                shadow_triangles: 1,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Planting::Standard;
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
        let (edge, yaw) = choose(&g, Standard(Preset::Keyaki), trees.around(g.xz));
        assert!(edge.key().starts_with("keyaki-edge-"));
        assert!(yaw.cos() < -0.99);
        assert_eq!(
            choose(
                &Generated { pinned: true, ..g },
                Standard(Preset::Keyaki),
                trees.around(g.xz)
            ),
            (edge, g.yaw)
        );
        assert!(
            choose(&g, Standard(Preset::Keyaki), [&g])
                .0
                .key()
                .starts_with("keyaki-open-")
        );
        assert_eq!(species(Prop::Tree, "desert"), None);
        assert_eq!(species(Prop::Fir, "rocky"), Some(Preset::Akamatsu));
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
            let selection = choose(tree, Standard(Preset::Sugi), index.around(tree.xz));
            assert_eq!(selection, choose(tree, Standard(Preset::Sugi), &trees));
        }
        let (i, yaw) = choose(&trees[0], Standard(Preset::Sugi), index.around(trees[0].xz));
        assert!(i.key().starts_with("sugi-forest-"));
        assert_eq!(yaw, trees[0].yaw);
    }

    #[test]
    fn inventory_crosses_regions_and_counts_the_subject_only_once() {
        let tree = Generated {
            id: 0,
            rule: 0,
            pinned: false,
            xz: [-50.01, 0.],
            yaw: 0.27,
            scale: STAND_SCALE,
        };
        let plot: Vec<_> = (1..=44)
            .map(|id| Generated {
                id,
                xz: [-49. + (id % 6) as f32, (id / 6) as f32 - 4.],
                ..tree
            })
            .collect();
        let mut bins = Neighbours::default();
        // This one lies just outside the inventory circle in an adjacent bin.
        let outside = Generated {
            id: 70,
            xz: [-60.02, 0.],
            ..tree
        };
        bins.add(&tree);
        bins.add(&outside);
        for (i, neighbour) in plot.iter().enumerate() {
            let (proto, yaw) = choose(&tree, Planting::Cedar, bins.around(tree.xz));
            assert_eq!(
                proto.stand(),
                Some(match i + 1 {
                    1..=6 => SugiStand::Clearing,
                    7..=23 => SugiStand::Margin,
                    24..=42 => SugiStand::Closed,
                    _ => SugiStand::Dense,
                })
            );
            if proto.stand() == Some(SugiStand::Margin) {
                assert!(yaw.cos() < 0.);
                let pin = Generated {
                    pinned: true,
                    ..tree
                };
                assert_eq!(
                    choose(&pin, Planting::Cedar, bins.around(tree.xz)),
                    (proto, tree.yaw)
                );
            }
            bins.add(neighbour);
        }
        // The same spacing means more competition for a taller stand.
        assert_eq!(stand(34, 34. * 3.), SugiStand::Closed);
        assert_eq!(stand(34, 34. * 3.45), SugiStand::Dense);
    }

    #[test]
    fn wrong_order_and_bad_colliders_fail_at_load() {
        let mut catalog = sample_catalog();
        assert!(catalog.radii().is_ok());
        catalog.prototypes.swap(0, 1);
        assert!(catalog.radii().is_err());
        catalog.prototypes.swap(0, 1);
        catalog.prototypes[5].radius = 0.;
        assert!(catalog.radii().is_err());
    }
}
