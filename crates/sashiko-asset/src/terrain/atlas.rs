//! Streaming catalog for 64 m terrain sectors. Every 8 m fallback vertex
//! is an exact subset of the near bed. Never materialize a world-size near grid.
use super::formations::{RockCatalog, decode_sites, site_bytes};
use super::*;
use sashiko_terrain::{
    BedrockSample, RockInstance, RockLibrary,
    atlas::{AtlasLayout, DETAIL_CELLS, DOWNSAMPLE, OVERVIEW_CELLS},
};

mod distant;
#[cfg(feature = "world-encode")]
pub use distant::distant_rocks;
mod stream;
mod window;
pub use stream::{AtlasStream, Update};
pub use window::{Arrival, AtlasWindow, Sector, StreamStats, Ticket};
#[cfg(test)]
mod tests;

pub const ATLAS_CURRENT: &str = "atlas.json";
const ATLAS_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtlasIndex {
    version: u32,
    /// When derived from a solved landscape, bind the sectors to its
    /// exact document (including placement, grades and material palette).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    document: Option<Digest>,
    layout: AtlasLayout,
    overview: BlobRef,
    floor: BlobRef,
    pages: Vec<BlobRef>,
    sites: Option<Vec<BlobRef>>,
    rocks: Option<RockCatalog>,
    distant: Vec<BlobRef>,
}

#[derive(Clone)]
pub struct TerrainAtlas {
    pub(crate) index: Arc<AtlasIndex>,
    fallback: TerrainSnapshot,
    floor: Arc<[f32]>,
    store: ObjectStore,
}

/// The same prototype count alone cannot identify a compatible catalog.
#[derive(Clone)]
pub struct AtlasLibrary {
    index: Arc<AtlasIndex>,
    library: Arc<RockLibrary>,
}
impl AtlasLibrary {
    pub fn shared(&self) -> &Arc<RockLibrary> {
        &self.library
    }
}

impl AtlasIndex {
    #[cfg(feature = "world-encode")]
    pub fn new(
        layout: AtlasLayout,
        overview: BlobRef,
        floor: BlobRef,
        pages: Vec<BlobRef>,
        sites: Option<Vec<BlobRef>>,
        rocks: Option<RockCatalog>,
        distant: Vec<BlobRef>,
    ) -> io::Result<Self> {
        let index = Self {
            version: ATLAS_VERSION,
            document: None,
            layout,
            overview,
            floor,
            pages,
            sites,
            rocks,
            distant,
        };
        index.check()?;
        Ok(index)
    }
    pub fn layout(&self) -> AtlasLayout {
        self.layout
    }
    #[cfg(feature = "world-encode")]
    pub fn with_document(mut self, document: Digest) -> Self {
        self.document = Some(document);
        self
    }
    pub fn document(&self) -> Option<Digest> {
        self.document
    }
    pub fn revision(&self) -> Digest {
        Digest::of(&serde_json::to_vec(self).expect("validated terrain atlas"))
    }
    pub fn pages(&self) -> &[BlobRef] {
        &self.pages
    }
    pub fn sites(&self) -> Option<&[BlobRef]> {
        self.sites.as_deref()
    }
    pub fn rocks(&self) -> Option<&RockCatalog> {
        self.rocks.as_ref()
    }
    pub fn objects(&self) -> impl Iterator<Item = &BlobRef> {
        [&self.overview, &self.floor]
            .into_iter()
            .chain(&self.pages)
            .chain(self.sites.iter().flatten())
            .chain(self.rocks.iter().flat_map(RockCatalog::objects))
            .chain(&self.distant)
    }
    pub fn open(root: &Path) -> io::Result<Self> {
        let expected: Digest = serde_json::from_slice(&bounded(&root.join(ATLAS_CURRENT), 128)?)?;
        let bytes = bounded(
            &root.join("revisions").join(expected.to_string()),
            MAX_INDEX,
        )?;
        let index: Self = serde_json::from_slice(&bytes)?;
        index.check()?;
        if index.revision() != expected {
            return Err(invalid("terrain atlas revision mismatch"));
        }
        Ok(index)
    }
    pub fn check(&self) -> io::Result<()> {
        let grid = self.layout.grid();
        let count = grid.tile_count();
        let near = self.layout.window([0; 2], [1; 2]).map_err(invalid)?;
        let valid = |r: &BlobRef, g: TerrainGrid| {
            [BYTES, PAINTED]
                .into_iter()
                .any(|b| r.size == ((g.cells() + 1).pow(2) * b) as u64)
        };
        if self.version != ATLAS_VERSION
            || self.distant.len()
                != self
                    .rocks
                    .as_ref()
                    .map_or(0, |_| usize::from(self.layout.side()))
            || self
                .distant
                .iter()
                .any(|p| p.size < 2 || p.size > distant::MAX_ROW)
            || self.pages.len() != count
            || !valid(&self.overview, self.layout.overview())
            || self.floor.size != (self.layout.overview().sample_count() * 4) as u64
            || self.pages.iter().any(|r| !valid(r, near))
            || self
                .sites
                .as_ref()
                .is_some_and(|v| v.len() != count || v.iter().any(|r| r.size != site_bytes(near)))
        {
            return Err(invalid("invalid terrain atlas dimensions or page sizes"));
        }
        if let Some(rocks) = &self.rocks {
            rocks.check(grid)?;
            if self.sites.is_none() || rocks.placements.iter().any(|p| p.size > 4 << 20) {
                return Err(invalid("missing strata or oversized sector formations"));
            }
        }
        Ok(())
    }
    pub fn load(self, store: ObjectStore) -> io::Result<TerrainAtlas> {
        self.check()?;
        let grid = self.layout.overview();
        let tile = decode(grid, &store.load(&self.overview)?)?;
        let floor = store
            .load(&self.floor)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_le_bytes(*v))
            .collect::<Vec<_>>();
        if floor
            .iter()
            .zip(tile.samples())
            .any(|(&f, p)| !(-100_000. ..=p.elevation).contains(&f))
        {
            return Err(invalid("invalid terrain atlas pond floor"));
        }
        let fallback = TerrainSnapshot::from_tiles(grid, 1, vec![tile]).map_err(invalid)?;
        Ok(TerrainAtlas {
            index: Arc::new(self),
            fallback,
            floor: floor.into(),
            store,
        })
    }
}

impl TerrainAtlas {
    pub fn open(root: &Path) -> io::Result<Self> {
        AtlasIndex::open(root)?.load(ObjectStore::new(root))
    }
    pub fn index(&self) -> &AtlasIndex {
        &self.index
    }
    pub fn overview(&self) -> &TerrainSnapshot {
        &self.fallback
    }
    /// Conservative standing-water bed on the overview lattice.
    pub fn pond_floor(&self) -> &[f32] {
        &self.floor
    }
    pub fn store(&self) -> &ObjectStore {
        &self.store
    }
    pub fn library(&self) -> io::Result<Option<AtlasLibrary>> {
        self.index
            .rocks
            .as_ref()
            .map(|catalog| {
                Ok(AtlasLibrary {
                    index: self.index.clone(),
                    library: catalog.library(&self.store)?,
                })
            })
            .transpose()
    }
    /// Synchronous worker operation. Oversized or partially loaded sectors
    /// never reach the render thread. Unknown and stale requests are separate.
    pub fn read(&self, id: TileId) -> io::Result<Sector> {
        let index = &self.index;
        let coarse = index.layout.grid();
        let i = coarse
            .tile_index(id)
            .ok_or_else(|| invalid("unknown atlas sector"))?;
        let grid = index.layout.window(id, [1, 1]).map_err(invalid)?;
        let page = index.pages[i];
        let tile = decode(grid, &self.store.load(&page)?)?;
        let [x, z] = coarse.tile_origin(id);
        let n = usize::from(OVERVIEW_CELLS);
        for j in 0..=n {
            for k in 0..=n {
                let sample = tile.samples()[(j * (grid.cells() + 1) + k) * DOWNSAMPLE];
                if self.fallback.vertex([x + k, z + j]) != sample {
                    return Err(invalid("near terrain disagrees with the overview"));
                }
            }
        }
        let mut bytes = page.size;
        let sites = if let Some(sites) = &index.sites {
            bytes += sites[i].size;
            Some(decode_sites(grid, &self.store.load(&sites[i])?)?)
        } else {
            None
        };
        let rocks = if let Some(r) = &index.rocks {
            bytes += r.placements[i].size;
            r.group(&self.store, coarse, id)?
        } else {
            vec![]
        };
        Ok(Sector {
            index: index.clone(),
            id,
            tile,
            sites,
            rocks,
            bytes,
        })
    }
}
