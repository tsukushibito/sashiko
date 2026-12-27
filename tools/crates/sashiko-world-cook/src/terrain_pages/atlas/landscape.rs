//! A solved landscape can keep the ecological and water fields resident
//! while the ground and rock meshes use the normal 64 m sector reader.
use super::*;
use sashiko_terrain::{RockKind, TerrainDetail, TerrainSnapshot, atlas::SECTOR_METRES};
use std::collections::BTreeMap;

/// Prepared once at publication. There is no world-sized 50 cm lattice.
pub struct LandscapeSectors<'a> {
    layout: AtlasLayout,
    cook: &'a TerrainCook,
    detail: &'a TerrainDetail,
    rocks: Option<AtlasRocks>,
    owners: BTreeMap<TileId, Vec<RockInstance>>,
}
impl<'a> LandscapeSectors<'a> {
    pub fn new(cook: &'a TerrainCook) -> io::Result<Self> {
        let [lo, hi] = cook.surface().grid().bounds();
        let unit = f32::from(SECTOR_METRES);
        let origin = lo.map(|x| (x / unit).round() as i32);
        let layout =
            AtlasLayout::new(origin, ((hi[0] - lo[0]) / unit).round() as u16).map_err(invalid)?;
        if layout.grid().bounds() != [lo, hi] {
            return Err(invalid("expected a square landscape aligned to 64 m"));
        }
        let mut owners = BTreeMap::<TileId, Vec<RockInstance>>::new();
        let mut groups = BTreeMap::new();
        let mut rocks = None;
        if let Some(field) = cook.rocks() {
            rocks = Some(AtlasRocks {
                library: field.library.clone(),
                mineral_surface: field.mineral_surface,
            });
            for &r in &field.instances {
                // A child can straddle the border. Keep the whole group
                // with its parent, as for ordinary sector-native placement.
                let owner = match r.parent {
                    Some(id) => groups.get(&id).copied(),
                    None => layout.sector([r.pose.center.x(), r.pose.center.z()]),
                }
                .ok_or_else(|| invalid("missing rock sector"))?;
                groups.insert(r.id, owner);
                owners
                    .entry(owner)
                    .or_default()
                    .push(RockInstance { owner, ..r });
            }
        }
        Ok(Self {
            layout,
            cook,
            detail: &cook.prepared()?.detail,
            rocks,
            owners,
        })
    }
    pub fn layout(&self) -> AtlasLayout {
        self.layout
    }
    pub fn rocks(&self) -> Option<&AtlasRocks> {
        self.rocks.as_ref()
    }
    pub fn read(&self, id: TileId, grid: TerrainGrid) -> io::Result<SectorSource> {
        if grid != self.layout.window(id, [1; 2]).map_err(invalid)? {
            return Err(invalid("wrong landscape sector window"));
        }
        let n = grid.cells() + 1;
        let mut samples = Vec::with_capacity(n * n);
        let geology = self.cook.bedrock();
        let mut sites = geology.map(|_| Vec::with_capacity(n * n));
        for z in 0..n {
            for x in 0..n {
                let p = grid.world([x, z]);
                let q = self
                    .cook
                    .surface()
                    .query(p)
                    .ok_or_else(|| invalid("outside the landscape"))?;
                let elevation = self
                    .detail
                    .height(p)
                    .ok_or_else(|| invalid("missing graded surface"))?;
                samples.push(TerrainSample {
                    elevation,
                    material: weights(q.material, 1.),
                    cover: weights(q.cover, q.cover.iter().sum()),
                    hardness: q.hardness.clamp(0., 1.),
                    soil_depth: q.soil_depth.clamp(0., 10000.),
                    permeability: q.permeability.clamp(0., 1.),
                    river_depth: q.river_depth.clamp(0., 10000.),
                    flow: q.flow.map(|v| v.clamp(-1000., 1000.)),
                });
                if let (Some(map), Some(list)) = (geology, &mut sites) {
                    list.push(
                        map.nearest(p)
                            .ok_or_else(|| invalid("missing geological site"))?,
                    );
                }
            }
        }
        let ground = Arc::new(TerrainTile::new(grid, samples).map_err(invalid)?);
        let mut rocks = self.owners.get(&id).cloned().unwrap_or_default();
        // A footpath can be narrower than one sector sample. Carry the
        // embedded depth of loose stones across the change of surface.
        // Never move colliders, attached fragments or their parents.
        if rocks.iter().any(|s| s.kind == RockKind::Scree) {
            let bed =
                TerrainSnapshot::from_tiles(grid, 1, vec![ground.clone()]).map_err(invalid)?;
            let parents = rocks
                .iter()
                .filter_map(|s| s.parent)
                .collect::<BTreeSet<_>>();
            for s in &mut rocks {
                if s.kind != RockKind::Scree || s.parent.is_some() || parents.contains(&s.id) {
                    continue;
                }
                let center = s.pose.center;
                let p = [center.x(), center.z()];
                let y = self
                    .detail
                    .height(p)
                    .ok_or_else(|| invalid("missing scree source"))?;
                let relative = center.y() - y;
                if relative.abs() <= s.pose.size.y() {
                    let surface = bed
                        .height(p)
                        .ok_or_else(|| invalid("missing scree destination"))?;
                    s.pose.center = [p[0], surface + relative, p[1]].into();
                }
            }
        }
        Ok(SectorSource {
            ground,
            sites: sites.map(Arc::from),
            rocks,
        })
    }
}

// Quantize cumulative area so all channels still add to their original
// total, including any unpainted fraction of the habitat mask.
fn weights<const N: usize>(channels: [f32; N], total: f32) -> [u8; N] {
    let mut sum = 0.;
    let mut previous = 0u8;
    std::array::from_fn(|i| {
        sum += channels[i];
        let end = ((if i + 1 == N { total } else { sum }) * 255.).round() as u8;
        let result = end.saturating_sub(previous);
        previous = end;
        result
    })
}
