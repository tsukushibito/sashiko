//! A local light estimate for an authoring pass. Sample the *original*
//! neighbours before changing any prototype. Neither tile enumeration nor
//! the orientation of the camera may influence the answer.
use super::*;
use std::collections::BTreeMap;

/// The three variants, in Studio's --habitats order, have a common bole.
/// Dimensions refer to the open-grown prototype at scale one.
pub struct CrownSet<'a> {
    pub stock: &'a Stock<'a>,
    pub height_m: f32,
    pub spread_m: f32,
}

struct Stem {
    site: usize,
    family: usize,
    xz: [f32; 2],
    base: f32,
    height: f32,
    radius: f32,
}

impl Stem {
    /// Estimate self-pruning and the direction of free space at the
    /// middle of the live crown. Only trees capable of shading it matter.
    fn form<'a>(
        &self,
        neighbours: impl Iterator<Item = &'a Self>,
        id: u64,
    ) -> (usize, Option<f32>) {
        let mut shade = 0.;
        let mut gap = [0.; 2];
        for other in neighbours {
            if self.site == other.site {
                continue;
            }
            let [x, z] = [0, 1].map(|i| self.xz[i] - other.xz[i]);
            let d = x.hypot(z);
            let reach = 1.28 * (self.radius + other.radius);
            let level = self.base + 0.41 * self.height;
            let top = other.base + other.height;
            if d >= reach || level >= top {
                continue;
            }
            let above = ((top - level) / (self.height * 0.48)).min(1.);
            let size = (other.radius / self.radius).min(1.);
            let w = above * size * (1. - (d / reach).powi(2));
            shade += w;
            let k = w / d.max(0.05);
            gap[0] += x * k;
            gap[1] += z * k;
        }
        let vigor = sample(id, 5) - 0.5;
        if shade < 0.69 + 0.45 * vigor {
            return (0, None);
        }
        if gap[0].hypot(gap[1]) > shade * (0.40 + 0.12 * vigor) {
            return (1, Some(gap[1].atan2(gap[0]) + (sample(id, 6) - 0.5) * 0.44));
        }
        if shade < 2.1 + 0.68 * vigor {
            (0, None)
        } else {
            (2, None)
        }
    }
}

/// Adapt newly planted crowns to their neighbours. Explicit stems before
/// `first` still cast shade but retain their design and orientation. Stock
/// not described by `families` is left alone. Returns counts by growth form.
pub fn fit_crowns(
    scene: &mut TerrainLayout,
    surface: &TerrainSnapshot,
    first: usize,
    families: &[CrownSet<'_>],
) -> io::Result<[usize; 3]> {
    let grid = surface.grid();
    scene.validate(grid).map_err(invalid)?;
    if first > scene.plants.len() {
        return Err(invalid("forest start out of range"));
    }
    let mut names = BTreeMap::new();
    for (i, f) in families.iter().enumerate() {
        let s = f.stock;
        if s.variants.len() != 3
            || !valid_asset_id(s.material)
            || !(0.1..=100.).contains(&f.height_m)
            || !(0.1..=100.).contains(&f.spread_m)
            || s.variants.iter().any(|&id| {
                !valid_asset_id(id)
                    || names.insert(id, i).is_some()
                    || scene.woodland.get(id).is_some_and(|old| old != s.material)
            })
        {
            return Err(invalid("invalid forest crown family"));
        }
    }
    let mut rows = Vec::new();
    let mut max_span = 0.5_f32;
    for (site, p) in scene.plants.iter().enumerate() {
        let Some(&family) = names.get(p.asset.as_str()) else {
            continue;
        };
        let f = &families[family];
        if !scene.woodland.contains_key(&p.asset) || p.trunk != f.stock.trunk {
            return Err(invalid("woodland trunk or material mismatch"));
        }
        let radius = f.spread_m * p.scale * 0.5;
        max_span = max_span.max(radius * 2.56);
        let base = surface
            .query(p.xz)
            .ok_or_else(|| invalid("woodland root outside terrain"))?
            .elevation;
        rows.push(Stem {
            site,
            family,
            xz: p.xz,
            base,
            radius,
            height: f.height_m * p.scale,
        });
    }
    rows.sort_unstable_by_key(|s| scene.plants[s.site].id);
    let mut boxes = BTreeMap::<[i32; 2], Vec<&Stem>>::new();
    let cell = |p: [f32; 2]| p.map(|x| (x / max_span).floor() as i32);
    for row in &rows {
        boxes.entry(cell(row.xz)).or_default().push(row);
    }
    let mut result = scene.clone();
    let mut counts = [0; 3];
    for row in &rows {
        if row.site < first {
            continue;
        }
        let [x, z] = cell(row.xz);
        let neighbours = (z.saturating_sub(1)..=z.saturating_add(1))
            .flat_map(|j| (x.saturating_sub(1)..=x.saturating_add(1)).map(move |i| [i, j]))
            .filter_map(|c| boxes.get(&c))
            .flatten()
            .copied();
        let p = &mut result.plants[row.site];
        let (form, angle) = row.form(neighbours, p.id);
        let f = families[row.family].stock;
        p.asset = f.variants[form].to_owned();
        if let Some(yaw) = angle {
            p.yaw = yaw;
        }
        counts[form] += 1;
        result
            .woodland
            .entry(p.asset.clone())
            .or_insert_with(|| f.material.to_owned());
    }
    result
        .woodland
        .retain(|id, _| result.plants.iter().any(|p| p.asset == *id));
    result.validate(grid).map_err(invalid)?;
    *scene = result;
    Ok(counts)
}
