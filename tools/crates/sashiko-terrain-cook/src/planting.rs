//! Deterministic, explicit placement. The resulting IDs and positions are
//! authored data, independent of the current camera and subsequent brush edits.
use super::*;
use sashiko_terrain::Plant;
mod forest;
pub use forest::{CrownSet, ForestLayer, ForestSite, Stock, fit_crowns};
#[derive(Clone)]
pub struct PlantBrush {
    pub asset: String,
    pub trunk: f32,
    pub density: f32,
    pub spacing: f32,
    pub min: f32,
    pub max: f32,
    pub seed: u64,
}
impl Default for PlantBrush {
    fn default() -> Self {
        Self {
            asset: String::new(),
            trunk: 0.,
            density: 1.5,
            spacing: 0.26,
            min: 0.75,
            max: 1.25,
            seed: 42,
        }
    }
}
pub fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
impl PlantBrush {
    pub fn stamp(
        &self,
        cook: &TerrainCook,
        points: &[[f32; 2]],
        radius: f32,
        scatter: bool,
        erase: bool,
    ) -> io::Result<TerrainDocument> {
        if points.is_empty()
            || points.len() > 4096
            || !(0.01..=36.).contains(&radius)
            || !(0.05..=10.).contains(&self.density)
            || !(0.02..=15.).contains(&self.spacing)
            || !(0.02..=self.max).contains(&self.min)
            || self.max > 10.
            || points.iter().any(|p| !cook.surface().grid().contains(*p))
        {
            return Err(invalid("invalid planting brush"));
        }
        let mut doc = cook.document().clone();
        let plants = &mut doc.scene.plants;
        if erase {
            plants.retain(|p| {
                !touches_path(points, p.xz, radius) || cook.protection(p.xz).unwrap_or(1.) > 0.
            });
            doc.scene
                .woodland
                .retain(|id, _| plants.iter().any(|p| &p.asset == id));
            return Ok(doc);
        }
        if self.asset.is_empty() {
            return Err(invalid("素材ライブラリで植生を選択してください"));
        }
        let mut state = self.seed;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 40) as f32 / 16_777_216.
        };
        let mut id = plants.iter().map(|p| p.id).max().unwrap_or_default();
        let mut trials = 0;
        for (i, &center) in points.iter().enumerate() {
            let area = if i == 0 {
                std::f32::consts::PI * radius * radius
            } else {
                distance(center, points[i - 1]) * radius * 2.
            };
            let count = if scatter {
                (area * self.density).ceil() as usize
            } else {
                1
            };
            trials += count;
            if trials > 65536 {
                return Err(invalid("散布範囲または密度を下げてください"));
            }
            for _ in 0..count {
                let mut xz = center;
                if scatter {
                    if i == 0 {
                        let (s, c) = (next() * std::f32::consts::TAU).sin_cos();
                        let r = next().sqrt() * radius;
                        xz[0] += s * r;
                        xz[1] += c * r;
                    } else {
                        let a = points[i - 1];
                        let d = distance(center, a);
                        let [dx, dz] = [center[0] - a[0], center[1] - a[1]];
                        let t = next();
                        let side = (next() * 2. - 1.) * radius / d;
                        xz = [a[0] + dx * t - dz * side, a[1] + dz * t + dx * side];
                    }
                }
                let scale = self.min + (self.max - self.min) * next();
                if cook.protection(xz).unwrap_or(1.) > 0.
                    || cook.surface().query(xz).is_none_or(|q| q.river_depth > 0.)
                    || plants.iter().any(|p| {
                        distance(xz, p.xz)
                            < self.spacing.max(p.trunk * p.scale + self.trunk * scale)
                    })
                {
                    if scatter {
                        continue;
                    }
                    return Err(invalid("保護範囲・水中・間隔を確認してください"));
                }
                if plants.len() >= sashiko_terrain::TerrainLayout::PLANT_CAPACITY {
                    return Err(invalid("植生の配置上限です"));
                }
                id = id
                    .checked_add(1)
                    .ok_or_else(|| invalid("instance ID overflow"))?;
                plants.push(Plant {
                    id,
                    asset: self.asset.clone(),
                    trunk: self.trunk,
                    xz,
                    yaw: next() * std::f32::consts::TAU,
                    scale,
                });
            }
            if !scatter {
                break;
            }
        }
        doc.scene.validate(doc.recipe.grid).map_err(invalid)?;
        Ok(doc)
    }
}

fn touches_path(points: &[[f32; 2]], at: [f32; 2], radius: f32) -> bool {
    distance(at, points[0]) <= radius
        || points.windows(2).any(|pair| {
            let [x, z] = pair[0];
            let dx = pair[1][0] - x;
            let dz = pair[1][1] - z;
            let t = (((at[0] - x) * dx + (at[1] - z) * dz)
                / (dx * dx + dz * dz).max(f32::MIN_POSITIVE))
            .clamp(0., 1.);
            distance(at, [x + t * dx, z + t * dz]) <= radius
        })
}
