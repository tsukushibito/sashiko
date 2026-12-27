//! Row-major cook with one row of edge samples. The sink gets each payload
//! as soon as it is ready, retaining just the coarse bed and its pond floor.
use super::*;
use crate::invalid;
use sashiko_asset::terrain::{
    atlas::{AtlasIndex, distant_rocks},
    formations::{RockCatalog, encode_sites},
};
use sashiko_terrain::{
    BedrockSample, RockField, RockInstance, RockLibrary, TerrainGrid, TerrainSample, TerrainTile,
    TileId,
    atlas::{AtlasLayout, DETAIL_CELLS, DOWNSAMPLE, OVERVIEW_CELLS},
};
use std::collections::BTreeSet;
mod floor;
mod landscape;
pub use landscape::LandscapeSectors;
mod generated;
pub use generated::GeneratedSectors;

#[derive(Clone)]
pub struct AtlasRocks {
    pub library: Arc<RockLibrary>,
    pub mineral_surface: bool,
}

pub struct SectorSource {
    pub ground: Arc<TerrainTile>,
    pub sites: Option<Arc<[BedrockSample]>>,
    /// Owners are global atlas IDs, independent of the source region's size.
    pub rocks: Vec<RockInstance>,
}
impl SectorSource {
    pub fn bed(ground: Arc<TerrainTile>) -> Self {
        Self {
            ground,
            sites: None,
            rocks: Vec::new(),
        }
    }
    pub fn from_cook(cook: &TerrainCook, local: TileId, owner: TileId) -> io::Result<Self> {
        let ground = cook
            .surface()
            .tile(local)
            .ok_or_else(|| invalid("missing cook sector"))?
            .clone();
        let sites = cook.bedrock().and_then(|b| b.tile(local)).cloned();
        let instances = cook.rocks().map_or(&[][..], |r| r.instances.as_slice());
        let start = instances.partition_point(|p| [p.owner[1], p.owner[0]] < [local[1], local[0]]);
        let rocks = instances[start..]
            .iter()
            .take_while(|r| r.owner == local)
            .map(|r| RockInstance { owner, ..*r })
            .collect();
        Ok(Self {
            ground,
            sites,
            rocks,
        })
    }
}

#[derive(PartialEq)]
struct Edge {
    samples: Vec<TerrainSample>,
    sites: Option<Vec<BedrockSample>>,
}
impl SectorSource {
    fn edge(&self, offset: usize, step: usize) -> Edge {
        let row = (0..=usize::from(DETAIL_CELLS)).map(|i| offset + step * i);
        Edge {
            samples: row.clone().map(|i| self.ground.samples()[i]).collect(),
            sites: self.sites.as_ref().map(|s| row.map(|i| s[i]).collect()),
        }
    }
}

pub fn cook_atlas(
    layout: AtlasLayout,
    rocks: Option<&AtlasRocks>,
    mut read: impl FnMut(TileId, TerrainGrid) -> io::Result<SectorSource>,
    mut sink: impl FnMut(BlobRef, &[u8]) -> io::Result<()>,
) -> io::Result<AtlasIndex> {
    let mut emit = |data: &[u8]| {
        let page = BlobRef::of(data);
        sink(page, data)?;
        Ok::<_, io::Error>(page)
    };
    let mut catalog = if let Some(r) = rocks {
        let shared = formations::Shared::new(&r.library)?;
        for payload in &shared.objects {
            emit(payload.bytes())?;
        }
        Some(RockCatalog {
            mineral_surface: r.mineral_surface,
            edge: r.library.material.edge,
            period_m: r.library.material.period_m,
            prototypes: shared.prototypes,
            maps: shared.maps,
            placements: Vec::new(),
        })
    } else {
        None
    };

    let grid = layout.grid();
    let side = usize::from(layout.side());
    let n = usize::from(DETAIL_CELLS);
    let m = usize::from(OVERVIEW_CELLS);
    let mut overview = vec![TerrainSample::soil(0.); grid.sample_count()];
    let mut floor = vec![f32::INFINITY; grid.sample_count()];
    let mut pages = Vec::with_capacity(grid.tile_count());
    let mut strata = Vec::new();
    let mut distant = Vec::new();
    let mut row = Vec::with_capacity(side);
    let mut ids = BTreeSet::new();
    let mut north: Vec<Option<Edge>> = (0..side).map(|_| None).collect();
    let mut west = None;
    for id in grid.tiles() {
        let near = layout.window(id, [1, 1]).map_err(invalid)?;
        let sector = read(id, near)?;
        let [x, z] = id.map(usize::from);
        let bed = sector.ground.samples();
        if bed.len() != (n + 1).pow(2)
            || sector
                .sites
                .as_ref()
                .is_some_and(|s| s.len() != bed.len() || s.iter().any(|p| !p.valid()))
        {
            return Err(invalid("invalid atlas sector data"));
        }
        if x > 0 && west.as_ref() != Some(&sector.edge(0, n + 1))
            || z > 0 && north[x].as_ref() != Some(&sector.edge(0, 1))
        {
            return Err(invalid(format!("seam mismatch in sector {id:?}")));
        }
        west = Some(sector.edge(n, n + 1));
        north[x] = Some(sector.edge(n * (n + 1), 1));
        for j in 0..=m {
            for i in 0..=m {
                overview[(z * m + j) * (side * m + 1) + x * m + i] =
                    bed[(j * (n + 1) + i) * DOWNSAMPLE];
            }
        }
        floor::include(&mut floor, layout, id, bed);
        pages.push(emit(&encode(&sector.ground))?);
        if let Some(s) = sector.sites {
            strata.push(emit(&encode_sites(&s))?);
        }
        if let Some(r) = &mut catalog {
            RockField::validate_group(grid, r.prototypes.len(), &sector.rocks).map_err(invalid)?;
            if sector
                .rocks
                .iter()
                .any(|a| a.owner != id || !ids.insert(a.id))
            {
                return Err(invalid("rock belongs to another sector or appears twice"));
            }
            r.placements
                .push(emit(&serde_json::to_vec(&sector.rocks)?)?);
            row.push(distant_rocks(near, &sector.rocks));
            if x + 1 == side {
                distant.push(emit(&serde_json::to_vec(&row)?)?);
                row.clear();
            }
        } else if !sector.rocks.is_empty() {
            return Err(invalid("sector missing shared rock library"));
        }
    }
    let tile = TerrainTile::new(layout.overview(), overview).map_err(invalid)?;
    let floor = floor
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let sites = (!strata.is_empty()).then_some(strata);
    AtlasIndex::new(
        layout,
        emit(&encode(&tile))?,
        emit(&floor)?,
        pages,
        sites,
        catalog,
        distant,
    )
}
