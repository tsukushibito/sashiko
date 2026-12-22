//! World startup uses the permanent bed. High resolution geometry is
//! requested by the consumer, never as a prerequisite for opening a map.
use super::*;
use crate::terrain::{DetailLevel, GroundPalette, GroundRelief, HydrologyMap, TerrainLayout};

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
        let base = atlas.overview();
        let cells = base.grid().cells();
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
        let pools = Arc::new(detail.drainage(Arc::new(HydrologyMap::build(base, stride)?))?);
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
        let mut runtime = Self::build(detail, scene, palette, pools, None, rocks, None)?;
        runtime.atlas = Some(AtlasTerrain {
            source: atlas,
            #[cfg(feature = "physics")]
            collision: None,
        });
        Ok(runtime)
    }
}
