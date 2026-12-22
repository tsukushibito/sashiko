//! A rolling producer for world-space landforms. One extra sector on
//! either side carries the derivative stencil, the candidates of crossing
//! rule cells and their debris. Closed-basin simulations enter through
//! SectorSource instead, after solving their shared catchment.
use super::*;
use crate::terrain::{TerrainDocument, TerrainSource};
use std::collections::BTreeMap;

const STRIP: [u16; 2] = [8, 2];

/// Row-major producer for `cook_atlas`. The source grid supplies a recipe,
/// not the world bounds. Landform stamps and the seed stay in world space.
pub struct GeneratedSectors {
    layout: AtlasLayout,
    source: TerrainDocument,
    previous: Option<TerrainCook>,
    ready: BTreeMap<TileId, SectorSource>,
    next: usize,
}

impl GeneratedSectors {
    pub fn new(layout: AtlasLayout, source: TerrainDocument) -> io::Result<Self> {
        if !matches!(
            source.recipe.source,
            TerrainSource::Generated { .. } | TerrainSource::Uniform { .. }
        ) || !source.layers.is_empty()
            || source.rivers.is_some()
            || source.recipe.erosion.steps != 0
        {
            return Err(invalid(
                "regional cook requires a world-space landform without closed-boundary operations",
            ));
        }
        if source.bedrock.as_ref().is_some_and(|b| {
            !b.patches.is_empty()
                || b.rocks.as_ref().is_some_and(|r| {
                    !r.pins.is_empty()
                        || !r.frozen.is_empty()
                        || !r.guides.is_empty()
                        || !r.reserves.is_empty()
                        || r.rules.iter().any(|rule| rule.spacing_m > 56)
                })
        }) {
            return Err(invalid(
                "use a precomposed sector source for local edits or long-range formations",
            ));
        }
        let mut s = Self {
            layout,
            source,
            previous: None,
            ready: BTreeMap::new(),
            next: 0,
        };
        s.generate([0, 0])?;
        Ok(s)
    }
    pub fn shared(&self) -> Option<AtlasRocks> {
        self.previous.as_ref()?.rocks().map(|r| AtlasRocks {
            library: r.library.clone(),
            mineral_surface: r.mineral_surface,
        })
    }
    pub fn read(&mut self, id: TileId, grid: TerrainGrid) -> io::Result<SectorSource> {
        if self.layout.grid().tile_index(id) != Some(self.next)
            || self.layout.window(id, [1; 2]).map_err(invalid)? != grid
        {
            return Err(invalid("out-of-order regional sector"));
        }
        if !self.ready.contains_key(&id) {
            self.generate(id)?;
        }
        let sector = self
            .ready
            .remove(&id)
            .ok_or_else(|| invalid("missing regional sector"))?;
        self.next += 1;
        Ok(sector)
    }
    fn generate(&mut self, first: TileId) -> io::Result<()> {
        let side = self.layout.side();
        let start = first.map(|v| v.saturating_sub(1));
        let end: TileId = std::array::from_fn(|i| (first[i] + STRIP[i]).min(side));
        let size = std::array::from_fn(|i| (end[i] + 1).min(side) - start[i]);
        let mut doc = self.source.clone();
        doc.recipe.grid = self.layout.window(start, size).map_err(invalid)?;
        let cook = TerrainCook::neighbour(doc, self.previous.as_ref())?;
        for z in first[1]..end[1] {
            for x in first[0]..end[0] {
                let local = [x - start[0], z - start[1]];
                let id = [x, z];
                self.ready
                    .insert(id, SectorSource::from_cook(&cook, local, id)?);
            }
        }
        self.previous = Some(cook);
        Ok(())
    }
}
