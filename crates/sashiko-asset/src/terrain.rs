//! Content-addressed terrain pages. The only mutable file is terrain.json.
//! Readers pin an index and may finish on that revision after a new publish.
use crate::{BlobRef, Digest, ObjectStore, invalid, world::bounded};
use sashiko_terrain::{TerrainGrid, TerrainSample, TerrainSnapshot, TerrainTile, TileId};
use serde::{Deserialize, Serialize};
use std::{io, path::Path, sync::Arc};

const VERSION: u32 = 2;
const PAINTED: usize = BYTES + 5;
const BYTES: usize = 32;
pub const CURRENT: &str = "terrain.json";
pub const MAX_INDEX: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainIndex {
    version: u32,
    grid: TerrainGrid,
    document: Digest,
    pages: Vec<BlobRef>,
}

impl TerrainIndex {
    pub fn grid(&self) -> TerrainGrid {
        self.grid
    }
    pub fn document(&self) -> Digest {
        self.document
    }
    pub fn pages(&self) -> &[BlobRef] {
        &self.pages
    }
    pub fn revision(&self) -> Digest {
        Digest::of(&serde_json::to_vec(self).expect("serializable terrain index"))
    }
    pub fn check(&self) -> io::Result<()> {
        let count = (self.grid.cells() + 1).pow(2) as u64;
        if !(1..=VERSION).contains(&self.version)
            || self.pages.len() != self.grid.tile_count()
            || self.pages.iter().any(|r| {
                r.size != count * BYTES as u64
                    && (self.version == 1 || r.size != count * PAINTED as u64)
            })
        {
            return Err(invalid(
                "invalid terrain index version, count or page length",
            ));
        }
        Ok(())
    }

    #[cfg(feature = "world-encode")]
    pub fn new(grid: TerrainGrid, document: Digest, pages: Vec<BlobRef>) -> io::Result<Self> {
        let index = Self {
            version: if pages
                .iter()
                .any(|p| p.size == ((grid.cells() + 1).pow(2) * PAINTED) as u64)
            {
                VERSION
            } else {
                1
            },
            grid,
            document,
            pages,
        };
        index.check()?;
        Ok(index)
    }
    pub fn open(root: &Path) -> io::Result<Self> {
        let digest = serde_json::from_slice(&bounded(&root.join(CURRENT), 128)?)?;
        Self::read(root, digest)
    }
    pub fn read(root: &Path, digest: Digest) -> io::Result<Self> {
        let index: Self = serde_json::from_slice(&bounded(
            &root.join("revisions").join(digest.to_string()),
            MAX_INDEX,
        )?)?;
        index.check()?;
        if index.revision() != digest {
            return Err(invalid("terrain revision mismatch"));
        }
        Ok(index)
    }

    /// Offline/load-worker operation. The index supplies the grid, so raw tile
    /// bytes may be shared by identical patches even across different worlds.
    pub fn load(&self, store: &ObjectStore, id: TileId) -> io::Result<Arc<TerrainTile>> {
        let i = self
            .grid
            .tile_index(id)
            .ok_or_else(|| invalid("tile outside terrain"))?;
        let page = self
            .pages
            .get(i)
            .ok_or_else(|| invalid("missing terrain page"))?;
        let count = (self.grid.cells() + 1).pow(2) as u64;
        let painted = page.size == count * PAINTED as u64 && self.version == VERSION;
        if !painted && (page.size != count * BYTES as u64 || !(1..=VERSION).contains(&self.version))
        {
            return Err(invalid("invalid terrain page"));
        }
        let bytes = store.load(page)?;
        let samples = bytes
            .chunks_exact(if painted { PAINTED } else { BYTES })
            .map(|b| {
                let f = |at: usize| f32::from_le_bytes(b[at..at + 4].try_into().unwrap());
                TerrainSample {
                    elevation: f(0),
                    soil_depth: f(4),
                    hardness: f(8),
                    permeability: f(12),
                    material: b[16..20].try_into().unwrap(),
                    river_depth: f(20),
                    flow: [f(24), f(28)],
                    cover: if painted {
                        b[BYTES..].try_into().unwrap()
                    } else {
                        [0; 5]
                    },
                }
            })
            .collect();
        TerrainTile::new(self.grid, samples)
            .map(Arc::new)
            .map_err(invalid)
    }

    pub fn snapshot(&self, store: &ObjectStore, generation: u64) -> io::Result<TerrainSnapshot> {
        self.check()?;
        let tiles = self
            .grid
            .tiles()
            .map(|id| self.load(store, id))
            .collect::<io::Result<_>>()?;
        TerrainSnapshot::from_tiles(self.grid, generation, tiles).map_err(invalid)
    }
}

/// Little-endian f32s and UNORM8x4 weights. Never serialize Rust layout.
#[cfg(feature = "world-encode")]
pub fn encode(tile: &TerrainTile) -> Vec<u8> {
    let painted = tile.samples().iter().any(|p| p.cover != [0; 5]);
    let mut out = Vec::with_capacity(tile.samples().len() * if painted { PAINTED } else { BYTES });
    for p in tile.samples() {
        for f in [p.elevation, p.soil_depth, p.hardness, p.permeability] {
            out.extend(f.to_le_bytes());
        }
        out.extend(p.material);
        for f in [p.river_depth, p.flow[0], p.flow[1]] {
            out.extend(f.to_le_bytes());
        }
        if painted {
            out.extend(p.cover);
        }
    }
    out
}
