//! Camera-independent scatter on a world lattice. The habitat rule picks
//! a stock and the scale from the local site. Existing stems take priority.
//! The resulting placements and shared material bindings are ordinary,
//! editable terrain data. There is no per-frame procedural scatter.
mod crowns;
use super::*;
pub use crowns::{CrownSet, fit_crowns};
use sashiko_math::Vec3;
use sashiko_terrain::{TerrainLayout, TerrainQuery, valid_asset_id};

pub struct Stock<'a> {
    pub variants: &'a [&'a str],
    pub material: &'a str,
    /// Radius in metres. Use zero for passable shrubs.
    pub trunk: f32,
}
pub struct ForestLayer {
    pub seed: u64,
    /// Half-open world bounds in metres, minimum then maximum.
    pub bounds: [[f32; 2]; 2],
    pub spacing: f32,
    pub clearance: f32,
}
#[derive(Clone, Copy)]
pub struct ForestSite {
    pub xz: [f32; 2],
    pub surface: TerrainQuery,
    key: u64,
}

fn hash(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn sample(key: u64, k: u64) -> f32 {
    (hash(key ^ k.wrapping_mul(0x9e3779b97f4a7c15)) >> 40) as f32 / 16_777_216.
}
impl ForestSite {
    pub fn variation(self, stream: u32) -> f32 {
        sample(self.key, stream as u64 + 8)
    }
    /// Relative insolation on a slope. A unit direction *towards* the
    /// sun at a representative hour suffices for this climate proxy.
    pub fn light(self, sun: Vec3) -> f32 {
        self.surface
            .normal
            .dot(sun.normalize_or_zero())
            .clamp(0., 1.)
    }
    /// Relative retention on this landform, not today's rainfall.
    pub fn moisture(self) -> f32 {
        let s = self.surface;
        let retention = (1. - 0.65 * s.permeability) * (1. - 0.65 * s.slope_rad.sin());
        let hollow = (s.curvature * 0.7).clamp(-0.25, 1.);
        (0.72 * retention + 0.24 * s.soil_depth.min(1.) + 0.33 * hollow).clamp(0., 1.)
    }
    /// Smooth local variation, shared between layers. Periods smaller
    /// than one centimetre have no practical meaning on this lattice.
    pub fn patch(self, seed: u64, period_m: f32) -> f32 {
        let [x, z] = self.xz;
        let period_m = period_m.max(0.01);
        geology::noise(seed, x / period_m, z / period_m)
    }
}
impl ForestLayer {
    /// Apply a layer atomically. Bounds and spacing are in metres. A site
    /// can be rejected or mapped to a (stock index, scale) by the author.
    /// Stock names must not reinterpret another material or a static tree.
    pub fn scatter(
        &self,
        layout: &mut TerrainLayout,
        surface: &TerrainSnapshot,
        stock: &[Stock<'_>],
        mut select: impl FnMut(ForestSite) -> Option<(usize, f32)>,
    ) -> io::Result<usize> {
        let [min, max] = self.bounds;
        let grid = surface.grid();
        if !(0.25..=256.).contains(&self.spacing)
            || !(0.0..=self.spacing).contains(&self.clearance)
            || !grid.contains(min)
            || !grid.contains(max)
            || (0..2).any(|a| min[a] >= max[a])
            || stock.is_empty()
            || stock.iter().any(|s| {
                s.variants.is_empty()
                    || !valid_asset_id(s.material)
                    || !(0.0..=3.).contains(&s.trunk)
                    || s.variants.iter().any(|id| !valid_asset_id(id))
            })
        {
            return Err(invalid("invalid forest bounds, spacing or stock"));
        }
        let mut names = std::collections::BTreeMap::new();
        for item in stock {
            for &name in item.variants {
                if names
                    .insert(name, item.material)
                    .is_some_and(|old| old != item.material)
                    || layout
                        .woodland
                        .get(name)
                        .is_some_and(|old| old != item.material)
                    || !layout.woodland.contains_key(name)
                        && layout.plants.iter().any(|p| p.asset == name)
                {
                    return Err(invalid("conflicting woodland stock"));
                }
            }
        }
        let [x0, z0] = min.map(|x| (x / self.spacing).floor() as i32);
        let [x1, z1] = max.map(|x| (x / self.spacing).ceil() as i32);
        if u64::from(x1.abs_diff(x0)) * u64::from(z1.abs_diff(z0)) > 1_048_576 {
            return Err(invalid("forest lattice too large"));
        }
        let mut result = layout.clone();
        let first = result.plants.len();
        let mut proposals = Vec::new();
        for iz in z0..z1 {
            for ix in x0..x1 {
                // Mix the layer before combining coordinates. Adjacent
                // seeds must not alias a neighbour's identity in another layer.
                let key = hash(hash(self.seed) ^ ((ix as u32 as u64) << 32) ^ iz as u32 as u64);
                let xz = [ix, iz].map(|x| x as f32);
                let xz = std::array::from_fn(|a| {
                    (xz[a] + 0.05 + 0.90 * sample(key, a as u64)) * self.spacing
                });
                if (0..2).any(|i| xz[i] < min[i] || xz[i] >= max[i]) {
                    continue;
                }
                let Some(q) = surface.query(xz) else {
                    continue;
                };
                if q.river_depth > 0. {
                    continue;
                }
                let Some((index, scale)) = select(ForestSite {
                    xz,
                    surface: q,
                    key,
                }) else {
                    continue;
                };
                let s = stock
                    .get(index)
                    .ok_or_else(|| invalid("unknown forest stock"))?;
                let id = s.variants[(sample(key, 2) * s.variants.len() as f32) as usize];
                proposals.push((key, id, s, xz, scale));
            }
        }
        // Random priority avoids directional bias in close pairs.
        proposals.sort_unstable_by_key(|p| p.0);
        let mut cells = std::collections::BTreeMap::<[i32; 2], Vec<[f32; 2]>>::new();
        let cell = |p: [f32; 2]| p.map(|x| (x / self.spacing).floor() as i32);
        for p in &result.plants {
            cells.entry(cell(p.xz)).or_default().push(p.xz);
        }
        for (key, id, s, xz, scale) in proposals {
            let [x, z] = cell(xz);
            if (z.saturating_sub(1)..=z.saturating_add(1)).any(|j| {
                (x.saturating_sub(1)..=x.saturating_add(1)).any(|i| {
                    cells.get(&[i, j]).is_some_and(|points| {
                        points.iter().any(|p| distance(xz, *p) < self.clearance)
                    })
                })
            }) {
                continue;
            }
            if result.plants.len() >= TerrainLayout::PLANT_CAPACITY {
                return Err(invalid("forest exceeds placement capacity"));
            }
            cells.entry([x, z]).or_default().push(xz);
            if !result.woodland.contains_key(id) {
                result.woodland.insert(id.to_owned(), s.material.to_owned());
            }
            result.plants.push(Plant {
                id: key.max(1),
                asset: id.to_owned(),
                xz,
                yaw: sample(key, 3) * std::f32::consts::TAU,
                scale,
                trunk: s.trunk,
            });
        }
        result.validate(grid).map_err(invalid)?;
        let added = result.plants.len() - first;
        *layout = result;
        Ok(added)
    }
}
