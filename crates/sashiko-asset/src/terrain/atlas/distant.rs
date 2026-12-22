//! A small row directory for the silhouettes beyond the detailed window.
//! Each occupied 16 m cell contributes at most one parent. Descendants stay
//! in their own detailed page, even across sector boundaries.
use super::*;
use sashiko_terrain::RockKind;
const CELLS: usize = 4;
const MAX_PER_SECTOR: usize = CELLS * CELLS;
pub(super) const MAX_ROW: u64 = 512 * 1024;

#[cfg(feature = "world-encode")]
pub fn distant_rocks(near: TerrainGrid, rocks: &[RockInstance]) -> Vec<RockInstance> {
    let [origin, end] = near.bounds();
    let mut selected: [Option<RockInstance>; MAX_PER_SECTOR] = [None; MAX_PER_SECTOR];
    for &r in rocks {
        let s = r.pose.size;
        if r.parent.is_some() || r.kind == RockKind::Scree || s.y() < 1.5 || s.x().max(s.z()) < 2.5
        {
            continue;
        }
        let coord = |p: f32, d: usize| {
            (((p - origin[d]) / (end[d] - origin[d]) * CELLS as f32) as usize).min(CELLS - 1)
        };
        let p = r.pose.center;
        let slot = &mut selected[coord(p.x(), 0) + CELLS * coord(p.z(), 1)];
        let area = |p: RockInstance| p.pose.size.y() * p.pose.size.x().max(p.pose.size.z());
        if slot.is_none_or(|prev| area(r) > area(prev) || (area(prev) == area(r) && r.id < prev.id))
        {
            *slot = Some(r);
        }
    }
    selected.into_iter().flatten().collect()
}

impl TerrainAtlas {
    /// Load one strip when building a coarse scene. No near samples, geology,
    /// fine placements or copies of the mineral textures are needed here.
    pub fn distant_row(&self, z: u16) -> io::Result<Vec<Vec<RockInstance>>> {
        let side = self.index.layout.side();
        if z >= side {
            return Err(invalid("distant terrain row out of bounds"));
        }
        let Some(catalog) = &self.index.rocks else {
            return Ok(vec![Vec::new(); usize::from(side)]);
        };
        let bytes = self.store.load(&self.index.distant[z as usize])?;
        let row: Vec<Vec<RockInstance>> = serde_json::from_slice(&bytes)?;
        if row.len() != usize::from(side) {
            return Err(invalid("invalid distant row size"));
        }
        for (x, group) in row.iter().enumerate() {
            if group.len() > MAX_PER_SECTOR
                || group.iter().any(|p| {
                    p.owner != [x as u16, z] || p.parent.is_some() || p.kind == RockKind::Scree
                })
            {
                return Err(invalid("invalid distant group"));
            }
            sashiko_terrain::RockField::validate_group(
                self.index.layout.grid(),
                catalog.prototypes.len(),
                group,
            )
            .map_err(invalid)?;
        }
        Ok(row)
    }
}
