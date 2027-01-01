//! Content-addressed terrain pages. The only mutable file is terrain.json.
//! Readers pin an index and may finish on that revision after a new publish.
use crate::{BlobRef, Digest, ObjectStore, invalid, world::bounded};
use sashiko_terrain::{TerrainGrid, TerrainSample, TerrainSnapshot, TerrainTile, TileId};
use serde::{Deserialize, Serialize};
use std::{io, path::Path, sync::Arc};

const VERSION: u32 = 5;
pub mod atlas;
pub mod formations;
#[cfg(test)]
mod tests;
pub mod timber;
use formations::Formations;
use sashiko_terrain::{HydrologyMap, PoolNetwork, TerrainDetail};

#[derive(Debug, Clone)]
pub struct TerrainAsset {
    pub bedrock: Option<sashiko_terrain::BedrockMap>,
    pub rocks: Option<Arc<sashiko_terrain::RockField>>,
    pub uptake: [f32; 2],
    pub scene: sashiko_terrain::TerrainLayout,
    pub detail: TerrainDetail,
    pub palette: sashiko_terrain::GroundPalette,
    pub pools: Option<Arc<PoolNetwork>>,
    pub revision: Digest,
    pub document: Digest,
    pub maps: std::collections::BTreeMap<String, BlobRef>,
    pub vegetation: std::collections::BTreeMap<String, BlobRef>,
}
impl TerrainAsset {
    pub fn open(root: &Path, limit: usize) -> io::Result<Self> {
        TerrainIndex::open(root)?.load_asset(&ObjectStore::new(root), limit)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainResources {
    pub formations: Option<Formations>,
    pub uptake: [f32; 2],
    pub scene: sashiko_terrain::TerrainLayout,
    pub palette: sashiko_terrain::GroundPalette,
    pub detail: Vec<BlobRef>,
    pub water: Option<[BlobRef; 2]>,
    #[serde(default)]
    pub maps: std::collections::BTreeMap<String, BlobRef>,
    pub vegetation: std::collections::BTreeMap<String, BlobRef>,
}
/// Logical texture keys shared by the publishing and loading paths.
pub const GROUND_MAPS: [&str; 12] = [
    "soil.rgba",
    "soil_n.rgba",
    "gravel.rgba",
    "gravel_n.rgba",
    "relief.rgba",
    "stone.rgba",
    "stone_n.rgba",
    "sward.rgba",
    "sward_relief.rgba",
    "irradiance.hdr16",
    "specular.hdr16",
    "brdf.hdr16",
];

/// The scan and matching profiles are only needed for shaped timber.
pub fn ground_maps(
    scene: &sashiko_terrain::TerrainLayout,
) -> impl Iterator<Item = &'static str> + use<> {
    let timber = scene
        .blocks
        .iter()
        .any(|b| b.finish.timber_profile().is_some());
    GROUND_MAPS
        .into_iter()
        .chain(timber.then_some("woodgrain.rgba"))
        .chain(timber.then_some(timber::FILE))
}

fn validate_map(name: &str, data: &[u8]) -> io::Result<()> {
    let bytes = match name {
        "brdf.hdr16" => 128 * 128 * 8,
        "specular.hdr16" => (0..5).map(|i| (256 >> i) * (128 >> i) * 8).sum(),
        "irradiance.hdr16" => 64 * 32 * 8,
        _ => {
            let (w, h, m): (usize, usize, usize) = match name {
                "sward.rgba" | "sward_relief.rgba" => (6144, 4096, 7),
                "stone.rgba" | "stone_n.rgba" | "woodgrain.rgba" => (1024, 1024, 11),
                _ => (2048, 2048, 12),
            };
            let header = [w, h, m].map(|v| (v as u32).to_le_bytes());
            if !data.starts_with(header.as_flattened()) {
                return Err(invalid("invalid terrain texture header"));
            }
            12 + (0..m).map(|i| (w >> i) * (h >> i) * 4).sum::<usize>()
        }
    };
    if data.len() != bytes {
        return Err(invalid("invalid terrain texture size"));
    }
    Ok(())
}
const PAINTED: usize = BYTES + 5;
const BYTES: usize = 32;
pub const CURRENT: &str = "terrain.json";
// Four 4096-entry page tables plus image references and the patch manifest.
pub const MAX_INDEX: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainIndex {
    version: u32,
    grid: TerrainGrid,
    document: Digest,
    pages: Vec<BlobRef>,
    resources: TerrainResources,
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
    pub fn resources(&self) -> &TerrainResources {
        &self.resources
    }
    pub fn objects(&self) -> impl Iterator<Item = &BlobRef> {
        self.pages
            .iter()
            .chain(&self.resources.detail)
            .chain(self.resources.water.iter().flatten())
            .chain(
                self.resources
                    .formations
                    .iter()
                    .flat_map(Formations::objects),
            )
            .chain(self.resources.maps.values())
            .chain(self.resources.vegetation.values())
    }
    pub fn load_asset(&self, store: &ObjectStore, limit: usize) -> io::Result<TerrainAsset> {
        self.check()?;
        if self
            .grid
            .tile_count()
            .saturating_mul(self.grid.cells().pow(2))
            .saturating_mul(2)
            > limit
        {
            return Err(invalid("terrain exceeds face budget"));
        }
        let base = self.snapshot(store, 1)?;
        let detail = TerrainDetail::decode(base, limit, |i| {
            Ok(store.load(&self.resources.detail[i])?.to_vec())
        })?;
        let pools = if let Some([ref m, ref p]) = self.resources.water {
            let map: HydrologyMap = serde_json::from_slice(&store.load(m)?)?;
            Some(Arc::new(PoolNetwork::decode(
                &detail,
                Arc::new(map),
                &store.load(p)?,
            )?))
        } else {
            None
        };
        let formations = self.resources.formations.as_ref();
        let bedrock = formations
            .map(|f| f.geology(store, self.grid))
            .transpose()?;
        let rocks = formations
            .and_then(|f| f.rocks.as_ref())
            .map(|r| r.load(store, self.grid))
            .transpose()?;
        Ok(TerrainAsset {
            bedrock,
            rocks,
            detail,
            pools,
            palette: self.resources.palette.clone(),
            uptake: self.resources.uptake,
            scene: self.resources.scene.clone(),
            document: self.document,
            maps: self.resources.maps.clone(),
            vegetation: self.resources.vegetation.clone(),
            revision: self.revision(),
        })
    }
    pub fn verify(&self, store: &ObjectStore) -> io::Result<()> {
        self.load_asset(store, 1_600_000)?;
        for b in self.resources.vegetation.values() {
            store.load(b)?;
        }
        for (name, b) in &self.resources.maps {
            let bytes = store.load(b)?;
            if name == timber::FILE {
                timber::Kit::read(&bytes, &self.resources.scene.blocks)?;
            } else {
                validate_map(name, &bytes)?;
            }
        }
        Ok(())
    }
    pub fn revision(&self) -> Digest {
        Digest::of(&serde_json::to_vec(self).expect("serializable terrain index"))
    }
    pub fn check(&self) -> io::Result<()> {
        if let Some(f) = &self.resources.formations {
            f.check(self.grid)?;
        }
        if !self.resources.vegetation.is_empty()
            && self
                .resources
                .vegetation
                .keys()
                .ne(plant_files(&self.resources.scene).iter())
        {
            return Err(invalid("incomplete vegetation catalog"));
        }
        if self
            .resources
            .uptake
            .iter()
            .any(|v| !(0.0..=16.).contains(v))
        {
            return Err(invalid("invalid substrate water response"));
        }
        self.resources.scene.validate(self.grid).map_err(invalid)?;
        sashiko_terrain::GroundMaterial::validate(&self.resources.palette).map_err(invalid)?;
        let count = (self.grid.cells() + 1).pow(2) as u64;
        if !self.resources.maps.is_empty() {
            let required = ground_maps(&self.resources.scene);
            let mut count = 0;
            for key in required {
                if !self.resources.maps.contains_key(key) {
                    return Err(invalid("incomplete ground material catalog"));
                }
                count += 1;
            }
            if count != self.resources.maps.len() {
                return Err(invalid("unexpected ground material"));
            }
        }
        if self.version != VERSION
            || self.resources.detail.len() != self.grid.tile_count()
            || self.objects().any(|o| o.size > 512 << 20)
            || self.pages.len() != self.grid.tile_count()
            || self
                .pages
                .iter()
                .any(|r| r.size != count * BYTES as u64 && r.size != count * PAINTED as u64)
        {
            return Err(invalid(
                "invalid terrain index version, count or page length",
            ));
        }
        Ok(())
    }

    #[cfg(feature = "world-encode")]
    pub fn new(
        grid: TerrainGrid,
        document: Digest,
        pages: Vec<BlobRef>,
        resources: TerrainResources,
    ) -> io::Result<Self> {
        let index = Self {
            version: VERSION,
            resources,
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
        if !painted && (page.size != count * BYTES as u64 || self.version != VERSION) {
            return Err(invalid("invalid terrain page"));
        }
        let bytes = store.load(page)?;
        decode(self.grid, &bytes)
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

/// Decode a single content-addressed intermediate tile using the runtime codec.
pub fn decode(grid: TerrainGrid, bytes: &[u8]) -> io::Result<Arc<TerrainTile>> {
    let count = (grid.cells() + 1).pow(2);
    let painted = bytes.len() == count * PAINTED;
    if !painted && bytes.len() != count * BYTES {
        return Err(invalid("invalid terrain tile length"));
    }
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
    TerrainTile::new(grid, samples)
        .map(Arc::new)
        .map_err(invalid)
}

pub fn plant_files(layout: &sashiko_terrain::TerrainLayout) -> std::collections::BTreeSet<String> {
    let mut files = std::collections::BTreeSet::new();
    if let Some(m) = &layout.meadow {
        for key in &m.stands {
            files.insert(format!("{key}.grass"));
            // The object store deduplicates these logical dependencies across stands.
            for slot in 0..3 {
                files.insert(format!("{key}.{slot}.gmap"));
            }
        }
    }
    for p in &layout.plants {
        if let Some(material) = layout.woodland.get(&p.asset) {
            files.insert(format!("{}.tree", p.asset));
            files.insert(format!("{material}.foliage"));
            continue;
        }
        if p.trunk > 0. {
            files.insert(format!("{}.tree", p.asset));
            if layout.grove.as_ref().is_some_and(|g| g.asset == p.asset) {
                files.insert(format!("{}.bark", p.asset));
                continue;
            }
            for name in ["bark.rgba", "wood_n.rgba", "twigs.rgba"] {
                files.insert(name.to_owned());
            }
        } else {
            files.insert("leaves.rgba".to_owned());
            files.insert(format!("{}.herb", p.asset));
        }
    }
    files
}
