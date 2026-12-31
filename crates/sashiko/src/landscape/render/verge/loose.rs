//! One deterministic walk for the loose fragments and the dimples beneath
//! them. Both passes run at preparation time, without storing a second scene.
use super::*;

const PATCHES: usize = 2700;

pub struct Chip {
    pub radius: f32,
    pub width: f32,
    pub lift: f32,
    pub bevel: f32,
    pub facets: u32,
}

impl Chip {
    pub fn new(seed: u32, compaction: f32) -> Self {
        let r = unit(seed ^ 26);
        let scale = 1. - 0.34 * compaction;
        let radius = scale * (0.007 + 0.060 * r * r);
        let thin = unit(seed ^ 73);
        let width = radius * (0.40 + 0.53 * unit(seed ^ 95));
        Self {
            radius,
            width,
            lift: width * (0.24 + 0.49 * thin) * (1. - 0.52 * compaction),
            bevel: 0.82 - 0.29 * thin,
            facets: if radius > 0.036 {
                9
            } else if radius > 0.018 {
                7
            } else {
                5
            },
        }
    }
}

pub enum Kind {
    Leaf,
    Moss { spread: f32 },
    Pebble(Chip),
}

pub struct Cluster {
    pub center: Vec3,
    pub seed: u32,
    pub branch: bool,
    organic: f32,
    count: u32,
}

impl Cluster {
    pub fn roots(center: Vec3, seed: u32) -> Self {
        Self {
            center,
            seed: seed ^ 2361,
            organic: 0.97,
            count: 14,
            branch: false,
        }
    }

    pub fn scatter(
        &self,
        land: &Ground,
        mut visit: impl FnMut(Vec3, Vec3, u32, Kind) -> Result<()>,
    ) -> Result<()> {
        for i in 0..self.count {
            let s = hash((self.seed ^ 2361).wrapping_add(i));
            let at = self.center + axis(TAU * unit(s ^ 36)) * (0.69 * unit(s ^ 16));
            let Some(compaction) = dry(land, at) else {
                continue;
            };
            if unit(s ^ 53) < compaction * 0.95 {
                continue;
            }
            let Some((at, up)) = contact(land, at) else {
                continue;
            };
            let choice = unit(s ^ 71);
            let kind = if choice < self.organic * 0.75 && up.y() > 0.73 {
                Kind::Leaf
            } else if choice < self.organic && compaction < 0.12 {
                Kind::Moss { spread: spread(s) }
            } else {
                Kind::Pebble(Chip::new(s, compaction))
            };
            visit(at, up, s, kind)?;
        }
        Ok(())
    }

    fn along(lane: &GroundTrack, center: Vec3, dir: Vec3, seed: u32) -> Self {
        let side = across(dir) * if seed & 1 == 0 { 1. } else { -1. };
        let edge = unit(seed ^ 72);
        let distance = if edge < 0.22 {
            lane.radius * unit(seed ^ 84) * 0.72
        } else if edge < 0.87 {
            lane.radius * (0.64 + 0.51 * unit(seed ^ 84)) + unit(seed ^ 23) * 0.69
        } else {
            lane.radius + 1. + unit(seed ^ 12) * 6.
        };
        let center = center + side * distance;
        let mix = noise(center.x() * 0.38, center.z() * 0.49);
        let verge = ((distance / lane.radius - 0.17) * 1.24).clamp(0., 1.);
        let organic = (0.53 + 0.78 * mix).clamp(0.04, 0.98) * (0.15 + 0.85 * verge);
        let density = (0.33 + 0.54 * verge + 0.42 * mix.abs()) * unit(seed ^ 49);
        Self {
            center,
            seed,
            organic,
            count: 5 + (23. * density) as u32,
            branch: verge > 0.32 && unit(seed ^ 341) < 0.30,
        }
    }
}

pub fn spread(s: u32) -> f32 {
    0.054 + 0.116 * unit(s ^ 26)
}

pub fn clusters(ground: &Ground, mut visit: impl FnMut(Cluster) -> Result<()>) -> Result<()> {
    let lanes = &ground.scene.tracks;
    let length: f32 = lanes
        .values()
        .flat_map(|t| t.path.windows(2))
        .map(|p| (plane(p[1]) - plane(p[0])).length())
        .sum();
    let spacing = (length / PATCHES as f32).max(0.49);
    for (id, lane) in lanes {
        let mut seed = id.bytes().fold(0x8532, |s, b| hash(s ^ u32::from(b)));
        sites(&lane.path, spacing, |center, dir| {
            seed = hash(seed.wrapping_add(1));
            visit(Cluster::along(lane, center, dir, seed))
        })?;
    }
    Ok(())
}
