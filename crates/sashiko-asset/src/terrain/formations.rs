//! Shared stone data and per-owner outcrops in v5 terrain revisions.
//! Page codecs are used by both the resident loader and streaming workers.
//! Each blob is checked by the object store before decoding.
use super::*;
use sashiko_terrain::{
    BedrockMap, BedrockSample, Geology, RockField, RockInstance, RockLibrary, RockMaterial,
    RockMesh, RockPrototype,
};

mod codec;
pub(super) use codec::{decode_sites, site_bytes};
#[cfg(feature = "world-encode")]
pub use codec::{encode_mesh, encode_sites};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Formations {
    pub sites: Vec<BlobRef>,
    pub rocks: Option<RockCatalog>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockCatalog {
    pub mineral_surface: bool,
    pub edge: u32,
    pub period_m: f32,
    pub maps: [BlobRef; 3],
    pub prototypes: Vec<PrototypePages>,
    /// Tile order is the same as the ground pages. Each cluster is stored
    /// exactly once, including all fragments on the other side of a seam.
    pub placements: Vec<BlobRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrototypePages {
    pub error: [f32; 3],
    pub lods: [BlobRef; 3],
    pub collision: BlobRef,
    pub indirect: BlobRef,
}

impl PrototypePages {
    pub fn objects(&self) -> impl Iterator<Item = &BlobRef> {
        self.lods.iter().chain([&self.collision, &self.indirect])
    }
    /// A worker can request any LOD or proxy without touching the others.
    pub fn mesh(store: &ObjectStore, page: &BlobRef) -> io::Result<RockMesh> {
        if page.size > codec::MAX_MESH {
            return Err(invalid("rock mesh exceeds page budget"));
        }
        codec::decode_mesh(&store.load(page)?)
    }
    pub fn load(&self, store: &ObjectStore) -> io::Result<RockPrototype> {
        let read = |p| Self::mesh(store, p);
        let prototype = RockPrototype {
            error: self.error,
            lods: [
                read(&self.lods[0])?,
                read(&self.lods[1])?,
                read(&self.lods[2])?,
            ],
            collision: read(&self.collision)?,
            indirect: read(&self.indirect)?,
        };
        prototype.validate().map_err(invalid)?;
        Ok(prototype)
    }
}

impl RockCatalog {
    pub fn objects(&self) -> impl Iterator<Item = &BlobRef> {
        self.maps
            .iter()
            .chain(self.prototypes.iter().flat_map(PrototypePages::objects))
            .chain(&self.placements)
    }
    pub(super) fn check(&self, grid: TerrainGrid) -> io::Result<()> {
        if !self.edge.is_power_of_two()
            || !(64..=4096).contains(&self.edge)
            || !(0.05..=128.).contains(&self.period_m)
            || !self.bounded_prototypes()
            || self.placements.len() != grid.tile_count()
            || self
                .maps
                .iter()
                .any(|p| p.size != 4 * ((u64::from(self.edge).pow(2) * 4 - 1) / 3))
            || self.prototypes.iter().any(|s| {
                !RockPrototype::valid_deviation(s.error)
                    || s.objects()
                        .any(|p| !(56..=codec::MAX_MESH).contains(&p.size))
            })
            || self
                .placements
                .iter()
                .any(|p| !(2..=16 << 20).contains(&p.size))
        {
            return Err(invalid("invalid rock catalog"));
        }
        Ok(())
    }
    pub fn material(&self, store: &ObjectStore) -> io::Result<Arc<RockMaterial>> {
        if self.maps.iter().any(|p| p.size > 96 << 20) {
            return Err(invalid("mineral image exceeds budget"));
        }
        let m = RockMaterial {
            edge: self.edge,
            period_m: self.period_m,
            color: store.load(&self.maps[0])?.to_vec(),
            relief: store.load(&self.maps[1])?.to_vec(),
            weather: store.load(&self.maps[2])?.to_vec(),
        };
        m.validate().map_err(invalid)?;
        Ok(Arc::new(m))
    }
    fn bounded_prototypes(&self) -> bool {
        let total = self
            .prototypes
            .iter()
            .flat_map(PrototypePages::objects)
            .try_fold(0u64, |sum, p| sum.checked_add(p.size));
        (1..=256).contains(&self.prototypes.len()) && total.is_some_and(|n| n <= 256 << 20)
    }
    pub fn library(&self, store: &ObjectStore) -> io::Result<Arc<RockLibrary>> {
        if !self.bounded_prototypes() {
            return Err(invalid("rock prototype budget"));
        }
        let prototypes = self
            .prototypes
            .iter()
            .map(|p| p.load(store))
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Arc::new(RockLibrary {
            prototypes,
            material: self.material(store)?,
        }))
    }
    pub fn group(
        &self,
        store: &ObjectStore,
        grid: TerrainGrid,
        id: TileId,
    ) -> io::Result<Vec<RockInstance>> {
        let blob = grid
            .tile_index(id)
            .and_then(|i| self.placements.get(i))
            .filter(|r| r.size <= 16 << 20)
            .ok_or_else(|| invalid("unknown placement page"))?;
        let entries: Vec<RockInstance> = serde_json::from_slice(&store.load(blob)?)?;
        if entries.iter().any(|p| p.owner != id) {
            return Err(invalid("mismatched rock owner"));
        }
        RockField::validate_group(grid, self.prototypes.len(), &entries).map_err(invalid)?;
        Ok(entries)
    }
    pub fn load(&self, store: &ObjectStore, grid: TerrainGrid) -> io::Result<Arc<RockField>> {
        self.check(grid)?;
        let mut instances = Vec::new();
        for id in grid.tiles() {
            let page = self.group(store, grid, id)?;
            if instances.len() + page.len() > 1_048_576 {
                return Err(invalid("too many rock placements"));
            }
            instances.extend(page);
        }
        RockField::validate_group(grid, self.prototypes.len(), &instances).map_err(invalid)?;
        Ok(Arc::new(RockField {
            library: self.library(store)?,
            instances,
            mineral_surface: self.mineral_surface,
        }))
    }
}

impl Formations {
    pub fn objects(&self) -> impl Iterator<Item = &BlobRef> {
        self.sites
            .iter()
            .chain(self.rocks.iter().flat_map(RockCatalog::objects))
    }
    pub(super) fn check(&self, g: TerrainGrid) -> io::Result<()> {
        if self.sites.len() != g.tile_count()
            || self.sites.iter().any(|p| p.size != codec::site_bytes(g))
        {
            return Err(invalid("invalid geological chart"));
        }
        if let Some(ref catalog) = self.rocks {
            catalog.check(g)?;
        }
        Ok(())
    }
    pub fn tile(
        &self,
        store: &ObjectStore,
        g: TerrainGrid,
        id: TileId,
    ) -> io::Result<Arc<[BedrockSample]>> {
        let blob = g
            .tile_index(id)
            .and_then(|i| self.sites.get(i))
            .filter(|p| p.size == codec::site_bytes(g))
            .ok_or_else(|| invalid("missing bedrock tile"))?;
        codec::decode_sites(g, &store.load(blob)?)
    }
    pub fn geology(&self, store: &ObjectStore, g: TerrainGrid) -> io::Result<BedrockMap> {
        let tiles = g
            .tiles()
            .map(|id| self.tile(store, g, id))
            .collect::<io::Result<Vec<_>>>()?;
        BedrockMap::from_tiles(g, tiles).map_err(invalid)
    }
}
