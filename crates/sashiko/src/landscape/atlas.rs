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
    resident_fields: bool,
    #[cfg(feature = "physics")]
    pub(super) collision: Option<collision::stream::Local>,
}
impl AtlasTerrain {
    pub fn resident_fields(&self) -> bool {
        self.resident_fields
    }
    pub fn source(&self) -> &TerrainAtlas {
        &self.source
    }
}

impl TerrainRuntime {
    /// Pair a solved, resident landscape with its mesh and rock sectors.
    /// This keeps the native grass anchors, drainage and VT inputs of the
    /// published landscape. It does not allocate a second 50 cm heightfield.
    pub fn with_sectors(
        mut self,
        atlas: TerrainAtlas,
        document: crate::asset::Digest,
    ) -> Result<Self> {
        let index = atlas.index();
        if !self.scene.rocks.is_empty()
            || self.scene.plants.iter().any(|p| {
                !self.scene.woodland.contains_key(&p.asset)
                    && self.scene.grove.as_ref().is_none_or(|g| p.asset != g.asset)
            })
        {
            return Err("sector landscapes require rock fields and instanced plant models".into());
        }
        if self.atlas.is_some()
            || index.document() != Some(document)
            || index.layout().grid().bounds() != self.detail.base().grid().bounds()
        {
            return Err("terrain sector source does not match the landscape".into());
        }
        // Placement pages address the resident prototypes by index. A
        // re-cook changing their order but not their count must not bind
        // different render, collision or indirect meshes. Compare one at
        // a time at attachment, never while walking across a sector.
        match (&self.rocks, index.rocks()) {
            (None, None) => {}
            (Some(r), Some(c))
                if r.mineral_surface == c.mineral_surface
                    && r.library.prototypes.len() == c.prototypes.len() =>
            {
                let m = &r.library.material;
                let maps = [&m.color, &m.relief, &m.weather].map(|b| crate::asset::BlobRef::of(b));
                if m.edge != c.edge || m.period_m != c.period_m || maps != c.maps {
                    return Err("terrain sector rock material mismatch".into());
                }
                for (p, source) in r.library.prototypes.iter().zip(&c.prototypes) {
                    if p != &source.load(atlas.store())? {
                        return Err("terrain sector rock prototype mismatch".into());
                    }
                }
            }
            _ => return Err("terrain sector rock library mismatch".into()),
        }
        self.atlas = Some(AtlasTerrain {
            source: atlas,
            resident_fields: true,
            #[cfg(feature = "physics")]
            collision: None,
        });
        Ok(self)
    }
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
            resident_fields: false,
            #[cfg(feature = "physics")]
            collision: None,
        });
        Ok(runtime)
    }
}
