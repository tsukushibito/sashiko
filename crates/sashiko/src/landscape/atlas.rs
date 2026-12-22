//! Permanent drainage and ground masks share the resident bed. Only a
//! world that fits inside the initial mesh window uses full resolution.
use super::*;
use crate::terrain::{
    DetailLevel, GroundPalette, GroundRelief, HydrologyMap, TerrainLayout, TerrainSnapshot,
};

pub(super) const NEAR_SIDE: u16 = 6;

fn resident_bed(atlas: &TerrainAtlas) -> Result<(TerrainSnapshot, Option<BedrockMap>)> {
    let layout = atlas.index().layout();
    let side = layout.side();
    let fallback = || (atlas.overview().clone(), None);
    if side > NEAR_SIDE {
        return Ok(fallback());
    }
    let grid = layout.window([0, 0], [side; 2])?;
    let mut tiles = Vec::with_capacity(grid.tile_count());
    let mut sites = Vec::new();
    for id in grid.tiles() {
        // A missing page must not prevent opening a published world.
        // Keep the whole auxiliary grid at one spacing in this case.
        let Ok(sector) = atlas.read(id) else {
            return Ok(fallback());
        };
        tiles.push(sector.tile().clone());
        if let Some(s) = sector.sites() {
            sites.push(s.clone());
        }
    }
    let bedrock = (!sites.is_empty())
        .then(|| BedrockMap::from_tiles(grid, sites))
        .transpose()?;
    Ok((TerrainSnapshot::from_tiles(grid, 1, tiles)?, bedrock))
}

/// An immutable revision with its own optional local collision world.
/// A reader runs outside this value so queries stay shareable.
pub struct AtlasTerrain {
    source: TerrainAtlas,
    #[cfg(feature = "physics")]
    pub(super) collision: Option<collision::stream::Local>,
}
impl AtlasTerrain {
    pub fn source(&self) -> &TerrainAtlas {
        &self.source
    }
}

impl TerrainRuntime {
    /// Bind a published revision to a game's layout and cover palette.
    /// The coarse snapshot also provides height and runoff outside the
    /// moving window. The catalog is loaded only once for all sectors.
    pub fn from_atlas(
        atlas: TerrainAtlas,
        scene: &TerrainLayout,
        palette: &GroundPalette,
    ) -> Result<Self> {
        let (surface, bedrock) = resident_bed(&atlas)?;
        let base = &surface;
        let cells = base.grid().dimensions()[0] - 1;
        let detail = TerrainDetail::sample(
            base,
            2 * cells * cells,
            |_| DetailLevel::Base,
            |p| GroundRelief {
                elevation: base.height(p.world).expect("overview vertex"),
                compaction: 0.,
            },
        )?;
        let stride = if cells > 256 {
            4
        } else if cells > 128 {
            2
        } else {
            1
        };
        let drainage = Arc::new(HydrologyMap::build(base, stride)?);
        let pools = Arc::new(if base.grid() == atlas.overview().grid() {
            detail.drainage_below(drainage, atlas.pond_floor())?
        } else {
            detail.drainage(drainage)?
        });
        let rocks = atlas.library()?.map(|catalog| {
            Arc::new(RockField {
                library: catalog.shared().clone(),
                instances: Vec::new(),
                mineral_surface: atlas
                    .index()
                    .rocks()
                    .expect("loaded catalog")
                    .mineral_surface,
            })
        });
        let mut runtime = Self::build(detail, scene, palette, pools, bedrock, rocks, None)?;
        runtime.atlas = Some(AtlasTerrain {
            source: atlas,
            #[cfg(feature = "physics")]
            collision: None,
        });
        Ok(runtime)
    }
}
