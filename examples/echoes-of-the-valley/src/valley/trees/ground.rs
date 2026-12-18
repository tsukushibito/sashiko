//! Plant selection is shared by the streamed scene and offline habitat checks.
//! Shade is sparse and belongs to a single immutable world revision.
use super::{BiomeMap, Forest, Generated, HashMap, Neighbours};
use sashiko::vegetation::herb::HerbKind;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Site {
    pub kind: HerbKind,
    pub scale: f32,
    pub far: f32,
}

pub(super) fn shade(map: &BiomeMap, trees: &Neighbours<'_>) -> HashMap<u64, f32> {
    let mut shade = HashMap::new();
    for g in (0..25)
        .flat_map(|i| map.generated([i % 5, i / 5]))
        .filter(|g| map.rules()[g.rule as usize].ground_cover)
    {
        let mut exposure = 1.;
        for t in trees.around(g.xz) {
            let distance = (g.xz[0] - t.xz[0]).hypot(g.xz[1] - t.xz[1]);
            if !g.pinned && distance < 0.13 * t.scale {
                // An unpinned site inside a trunk is unavailable even for ferns.
                exposure = -1.;
                break;
            }
            if map.rules()[t.rule as usize].asset != "sapling" {
                exposure *= 1. - 0.72 * (1. - distance / (1.35 * t.scale)).max(0.);
            }
        }
        if exposure < 1. {
            shade.insert(g.id, exposure);
        }
    }
    shade
}

impl Forest {
    pub(crate) fn ground_cover(&self, map: &BiomeMap, g: &Generated) -> Option<Site> {
        let rule = &map.rules()[g.rule as usize];
        if !rule.ground_cover {
            return None;
        }
        let light = self.shade.get(&g.id).copied().unwrap_or(1.);
        if light < 0. {
            return None;
        }
        let moisture = map
            .sample(g.xz)
            .and_then(|s| s.environment("moisture"))
            .unwrap_or(0.5)
            .clamp(0., 1.);
        let (kind, far, suitability, size) = match rule.asset.as_str() {
            "grass" => (
                HerbKind::Grass,
                45.,
                0.32 + 0.68 * light,
                1.05 + 0.36 * moisture,
            ),
            "fern" => (HerbKind::Fern, 45., 1., 1.1 - light * 0.24),
            "sasa" => (
                HerbKind::Sasa,
                55.,
                0.45 + 0.8 * moisture,
                0.86 + 0.32 * moisture,
            ),
            "flowers" => {
                // Spatially coherent patches of one colour, independent of streaming order.
                let [x, z] = g.xz;
                let blue =
                    0.5 + 0.25 * (x * 0.41 + z * 0.23).sin() + 0.25 * (x * 0.18 - z * 0.64).cos()
                        < moisture * 0.66;
                (
                    if blue {
                        HerbKind::BlueFlower
                    } else {
                        HerbKind::YellowFlower
                    },
                    40.,
                    light * light,
                    1.35,
                )
            }
            _ => return None,
        };
        // Use the high bits for thinning, the low bits for the prototype variant.
        let chance = (g.id >> 40) as f32 / 16777216.;
        (g.pinned || chance < suitability).then_some(Site {
            kind,
            scale: g.scale * size,
            far,
        })
    }
}
