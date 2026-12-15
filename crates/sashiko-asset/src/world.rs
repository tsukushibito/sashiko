//! Sparse Y-up world layers. All addresses are derived from typed coordinates.
//! A reader resolves the active index once and never follows a moving pointer
//! while loading its chunks. Changes are installed at the next open.
use crate::vt::{PageArchive, PageProducer};
use crate::{Digest, invalid};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Read},
    path::Path,
};

#[cfg(feature = "world-cook")]
mod cook;
#[cfg(feature = "world-cook")]
pub use cook::WorldSource;
#[cfg(feature = "world-cook")]
pub mod biome;
mod habitat;
pub mod route;
mod scatter;
pub use scatter::{Generated, RuleInfo};
mod surface;
pub use habitat::{BiomeInfo, BiomeMap, BiomeSample, MAX_BIOMES, MAX_FIELDS, MAX_MATERIALS};
pub use surface::SurfacePaging;

/// Integer metres for the origin, region width and distance between samples.
/// Sample addresses are global lattice coordinates, placements are in metres.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub world: String,
    /// Identifies the procedural base and the project's placement vocabulary.
    pub base: u32,
    pub origin: [i32; 2],
    pub dimensions: [u16; 2],
    pub region_m: u16,
    pub step_m: u16,
}

impl Grid {
    /// Inclusive lattice coordinates including the world's last shared edge.
    pub fn lattice_bounds(&self) -> io::Result<[[i16; 2]; 2]> {
        let step = i64::from(self.step_m);
        if step == 0
            || self.region_m == 0
            || !self.region_m.is_multiple_of(self.step_m)
            || self.dimensions.contains(&0)
        {
            return Err(invalid("invalid terrain grid spacing"));
        }
        let mut bounds = [[0; 2]; 2];
        for (i, origin) in self.origin.map(i64::from).into_iter().enumerate() {
            let end = origin + i64::from(self.dimensions[i]) * i64::from(self.region_m);
            if origin % step != 0 {
                return Err(invalid("terrain grid is not aligned to its sample spacing"));
            }
            for (bound, value) in bounds.iter_mut().zip([origin, end]) {
                bound[i] = i16::try_from(value / step)
                    .map_err(|_| invalid("terrain outside sample coordinates"))?;
            }
        }
        Ok(bounds)
    }

    pub fn owner(&self, point: [i16; 2], terrain: bool) -> io::Result<[u16; 2]> {
        let mut cell = [0; 2];
        let scale = if terrain { self.step_m } else { 1 };
        if self.region_m == 0 || scale == 0 {
            return Err(invalid("zero world grid spacing"));
        }
        for axis in 0..2 {
            let metres = i64::from(point[axis]) * i64::from(scale);
            let offset = metres - i64::from(self.origin[axis]);
            let size = i64::from(self.region_m);
            let end = size * i64::from(self.dimensions[axis]);
            // Interior seams belong to the positive neighbour. The final
            // sample belongs to the last cell, including the outer corner.
            if end == 0 || offset < 0 || offset > end || (!terrain && offset == end) {
                return Err(invalid(format!("outside world grid: {point:?}")));
            }
            cell[axis] = (offset.min(end - 1) / size) as u16;
        }
        Ok(cell)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub samples: usize,
    pub placements: usize,
}

/// ID is stable across moves. Scale, turn and kind are project-defined codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub id: String,
    pub kind: String,
    pub x: i16,
    pub z: i16,
    pub scale: u8,
    pub turn: u8,
}

pub type Sample = ([i16; 2], i16);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layers {
    pub terrain: Vec<Sample>,
    pub routes: Option<std::sync::Arc<route::Routes>>,
    pub placements: Vec<Placement>,
    pub biomes: Option<std::sync::Arc<BiomeMap>>,
}

/// Immutable generation. Only the directory is read eagerly for virtual
/// textures. Workers use its fixed generation path even after publication.
#[derive(Debug)]
pub struct Snapshot {
    pub revision: Digest,
    pub layers: Layers,
    pub surface: Option<std::sync::Arc<PageArchive>>,
}

impl Snapshot {
    pub fn verify_pages(&self) -> io::Result<()> {
        if let Some(archive) = &self.surface {
            archive.verify()?;
        }
        Ok(())
    }
}

fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Layers {
    fn check(&mut self, grid: &Grid, limits: Limits) -> io::Result<()> {
        if grid.world.is_empty()
            || grid.dimensions.contains(&0)
            || grid.step_m == 0
            || grid.region_m == 0
            || !grid.region_m.is_multiple_of(grid.step_m)
            || self.terrain.len() > limits.samples
            || self.placements.len() > limits.placements
            || self.biomes.as_ref().is_some_and(|map| map.grid() != grid)
        {
            return Err(invalid("invalid world grid or layer capacity exceeded"));
        }
        self.terrain.sort_unstable_by_key(|s| s.0);
        self.placements.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        if self.terrain.windows(2).any(|p| p[0].0 == p[1].0)
            || self.terrain.iter().any(|(_, d)| *d == 0)
        {
            return Err(invalid("duplicate or empty terrain sample"));
        }
        if self.placements.windows(2).any(|p| p[0].id == p[1].id)
            || self
                .placements
                .iter()
                .any(|p| !identifier(&p.id) || !identifier(&p.kind))
        {
            return Err(invalid("duplicate or invalid placement ID or kind"));
        }
        Ok(())
    }

    /// Load the active generation. The caller supplies the expected project
    /// contract and independent limits before any variable-sized chunk is read.
    pub fn open(root: &Path, expected: &Grid, limits: Limits) -> io::Result<Snapshot> {
        let pointer = bounded(&root.join("current"), 65)?;
        let revision = std::str::from_utf8(&pointer)
            .map_err(invalid)?
            .trim_end()
            .parse::<Digest>()?;
        let path = root.join(revision.to_string());
        let bytes = bounded(&path.join("index.json"), 4 << 20)?;
        if Digest::of(&bytes) != revision {
            return Err(invalid("corrupt world index"));
        }
        let index: Index = serde_json::from_slice(&bytes)?;
        if index.version != VERSION || index.grid != *expected {
            return Err(invalid("unsupported world version or different base grid"));
        }
        let mut seen = BTreeSet::new();
        let mut layers = Self::default();
        if let Some(hash) = index.routes {
            let data = bounded(&path.join("routes.json"), route::BYTE_LIMIT)?;
            if Digest::of(&data) != hash {
                return Err(invalid("damaged route data"));
            }
            layers.routes = Some(route::Routes::decode(&data, expected)?.into());
        }
        let mut map = index
            .biomes
            .map(|profile| BiomeMap::allocate(expected, profile))
            .transpose()?;
        let mut remaining = if map.is_some() {
            expected
                .dimensions
                .map(usize::from)
                .into_iter()
                .product::<usize>()
        } else {
            0
        };
        let mut generated = BTreeSet::new();
        let expected_count = map.as_ref().map_or(0, |m| m.profile.generated);
        for chunk in index.chunks {
            if !seen.insert((chunk.cell, chunk.layer)) {
                return Err(invalid("duplicate world chunk"));
            }
            let max = match chunk.layer {
                Layer::Scatter => (expected_count - generated.len()) * scatter::RECORD_BYTES,
                Layer::Biomes => map
                    .as_ref()
                    .ok_or_else(|| invalid("unexpected biome data"))?
                    .bytes(chunk.cell)?,
                Layer::Terrain => (limits.samples - layers.terrain.len()).saturating_mul(6),
                Layer::Placements => {
                    (limits.placements - layers.placements.len()).saturating_mul(136)
                }
            };
            let file = chunk.filename();
            if chunk.bytes == 0 || chunk.bytes > max {
                return Err(invalid(format!("invalid chunk size: {file}")));
            }
            let bytes = bounded(&path.join(&file), chunk.bytes)?;
            if bytes.len() != chunk.bytes || Digest::of(&bytes) != chunk.hash {
                return Err(invalid(format!("corrupt world chunk: {file}")));
            }
            if chunk.layer == Layer::Biomes {
                map.as_mut().unwrap().decode(chunk.cell, &bytes)?;
                remaining -= 1;
                continue;
            }
            if chunk.layer == Layer::Scatter {
                map.as_mut()
                    .ok_or_else(|| invalid("unexpected scatter data"))?
                    .decode_scatter(chunk.cell, &bytes, &mut generated)?;
                continue;
            }
            let mut input = bytes.as_slice();
            while !input.is_empty() {
                let mut short = || {
                    let mut n = [0; 2];
                    input.read_exact(&mut n)?;
                    Ok::<_, io::Error>(i16::from_le_bytes(n))
                };
                let (x, z) = (short()?, short()?);
                if expected.owner([x, z], chunk.layer == Layer::Terrain)? != chunk.cell {
                    return Err(invalid(format!("wrong owner: {file}")));
                }
                match chunk.layer {
                    Layer::Biomes | Layer::Scatter => unreachable!(),
                    Layer::Terrain => layers.terrain.push(([x, z], short()?)),
                    Layer::Placements => {
                        if layers.placements.len() == limits.placements {
                            return Err(invalid("placement capacity exceeded"));
                        }
                        let mut header = [0; 4];
                        input.read_exact(&mut header)?;
                        let [scale, turn, n, m] = header;
                        let mut string = |n: u8| {
                            let bytes = input
                                .split_off(..usize::from(n))
                                .ok_or_else(|| invalid("truncated placement"))?;
                            std::str::from_utf8(bytes)
                                .map(str::to_owned)
                                .map_err(invalid)
                        };
                        layers.placements.push(Placement {
                            id: string(n)?,
                            kind: string(m)?,
                            x,
                            z,
                            scale,
                            turn,
                        });
                    }
                }
            }
        }
        if remaining != 0 || expected_count != generated.len() {
            return Err(invalid("incomplete biome map"));
        }
        layers.biomes = map.map(std::sync::Arc::new);
        layers.check(expected, limits)?;
        let surface = match (
            layers.biomes.as_ref().and_then(|m| m.profile.paging),
            index.pages,
        ) {
            (Some(config), Some(hash)) => {
                let archive = PageArchive::open(&path.join("surface"), hash)?;
                if archive.layout() != config.layout(expected)? {
                    return Err(invalid("VT layout mismatch"));
                }
                Some(std::sync::Arc::new(archive))
            }
            (None, None) => None,
            _ => return Err(invalid("missing or unexpected VT directory")),
        };
        Ok(Snapshot {
            revision,
            layers,
            surface,
        })
    }
}

fn bounded(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    File::open(path)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?
        .take((max as u64).saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() > max {
        return Err(invalid(format!("oversized file: {}", path.display())));
    }
    Ok(buf)
}

const VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u32,
    grid: Grid,
    biomes: Option<habitat::Profile>,
    pages: Option<Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    routes: Option<Digest>,
    chunks: Vec<Chunk>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Chunk {
    cell: [u16; 2],
    layer: Layer,
    bytes: usize,
    hash: Digest,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Layer {
    Terrain,
    Placements,
    Biomes,
    Scatter,
}

impl Layer {
    fn name(self) -> &'static str {
        match self {
            Self::Terrain => "terrain",
            Self::Placements => "placements",
            Self::Biomes => "biomes",
            Self::Scatter => "scatter",
        }
    }
}

impl Chunk {
    fn filename(&self) -> String {
        format!(
            "{}-{}-{}.bin",
            self.cell[0],
            self.cell[1],
            self.layer.name()
        )
    }
}
