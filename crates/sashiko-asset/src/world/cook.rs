//! Authoring-only I/O. Both outputs are built in new directories. Publishing
//! a verified generation is a separate operation owned by the review tool.
use super::biome::{BiomeSource, CellEdits};
use super::*;
use std::{collections::BTreeMap, fs};

#[derive(Default)]
struct Cell {
    terrain: Vec<Sample>,
    placements: Vec<Placement>,
}

pub(super) fn json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let mut data = serde_json::to_vec_pretty(value)?;
    data.push(b'\n');
    fs::write(path, data)
}

/// Authored data only. A cooked snapshot never needs the procedural rules.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct WorldSource {
    pub layers: Layers,
    pub routes: Vec<route::Route>,
    pub biomes: Option<BiomeSource>,
}

impl WorldSource {
    /// Read only the editable centre lines for the review handoff. A missing
    /// file denotes an empty network, just as in the full source reader.
    pub fn read_routes(root: &Path) -> io::Result<Vec<route::Route>> {
        let path = root.join("routes.json");
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => return Err(invalid("expected regular routes.json")),
            Err(e) if e.kind() == io::ErrorKind::NotFound && root.is_dir() => return Ok(Vec::new()),
            Err(e) => return Err(e),
        }
        let mut routes: Vec<route::Route> =
            serde_json::from_slice(&bounded(&path, route::BYTE_LIMIT)?)?;
        routes.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        if routes.windows(2).any(|p| p[0].id == p[1].id) {
            return Err(invalid("duplicate route ID"));
        }
        Ok(routes)
    }

    /// Read sparse source directories. A missing layer means an empty layer.
    /// Reject unknown files so a typo cannot silently erase a region.
    pub fn read(root: &Path, grid: &Grid, limits: Limits) -> io::Result<Self> {
        let source: Grid = serde_json::from_slice(&bounded(&root.join("world.json"), 65536)?)?;
        if source != *grid {
            return Err(invalid("source belongs to another project or base"));
        }
        let mut layers = Layers::default();
        let mut edits = CellEdits::default();
        let mut has_catalog = false;
        let mut routes = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if entry.file_name() == "routes.json" && entry.file_type()?.is_file() {
                routes = Self::read_routes(root)?;
                continue;
            }
            if entry.file_name() == "biomes" && entry.file_type()?.is_dir() {
                has_catalog = true;
                continue;
            }
            if entry.file_name() == "world.json" && entry.file_type()?.is_file() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("invalid source path"))?;
            let (x, z) = name
                .split_once('-')
                .ok_or_else(|| invalid(format!("unexpected world source {name}")))?;
            let cell = [
                x.parse::<u16>().map_err(invalid)?,
                z.parse::<u16>().map_err(invalid)?,
            ];
            if !entry.file_type()?.is_dir()
                || name != format!("{}-{}", cell[0], cell[1])
                || cell[0] >= grid.dimensions[0]
                || cell[1] >= grid.dimensions[1]
            {
                return Err(invalid(format!("invalid cell directory {name}")));
            }
            for file in fs::read_dir(entry.path())? {
                let file = file?;
                if !file.file_type()?.is_file() {
                    return Err(invalid("expected a regular layer file"));
                }
                if file.file_name() == "terrain.json" {
                    let bytes = bounded(&file.path(), 16 << 20)?;
                    for sample in serde_json::from_slice::<Vec<Sample>>(&bytes)? {
                        if grid.owner(sample.0, true)? != cell
                            || layers.terrain.len() == limits.samples
                        {
                            return Err(invalid(format!("terrain address or capacity in {name}")));
                        }
                        layers.terrain.push(sample);
                    }
                } else if file.file_name() == "placements.json" {
                    let bytes = bounded(&file.path(), 16 << 20)?;
                    for p in serde_json::from_slice::<Vec<Placement>>(&bytes)? {
                        if grid.owner([p.x, p.z], false)? != cell
                            || layers.placements.len() == limits.placements
                        {
                            return Err(invalid(format!(
                                "placement address or capacity in {name}"
                            )));
                        }
                        layers.placements.push(p);
                    }
                } else {
                    edits.read_layer(
                        &file.file_name().to_string_lossy(),
                        &file.path(),
                        grid,
                        cell,
                    )?;
                }
            }
        }
        layers.check(grid, limits)?;
        let biomes = if has_catalog {
            Some(BiomeSource::read(root, edits, grid)?)
        } else if edits == CellEdits::default() {
            None
        } else {
            return Err(invalid("biome edits require a catalog"));
        };
        Ok(Self {
            layers,
            biomes,
            routes,
        })
    }

    pub fn write(&self, root: &Path, grid: &Grid, limits: Limits) -> io::Result<()> {
        let mut layers = self.layers.clone();
        layers.check(grid, limits)?;
        fs::create_dir(root)?;
        json(&root.join("world.json"), grid)?;
        if !self.routes.is_empty() {
            json(&root.join("routes.json"), &self.routes)?;
        }
        for (cell, data) in layers.partition(grid)? {
            let dir = root.join(format!("{}-{}", cell[0], cell[1]));
            fs::create_dir(&dir)?;
            if !data.terrain.is_empty() {
                let points: Vec<_> = data
                    .terrain
                    .iter()
                    .map(serde_json::to_string)
                    .collect::<Result<_, _>>()?;
                fs::write(
                    dir.join("terrain.json"),
                    format!("[\n  {}\n]\n", points.join(",\n  ")),
                )?;
            }
            if !data.placements.is_empty() {
                json(&dir.join("placements.json"), &data.placements)?;
            }
        }
        if let Some(biomes) = &self.biomes {
            biomes.write(grid, root)?;
        }
        Ok(())
    }
}

impl Layers {
    fn partition(self, grid: &Grid) -> io::Result<BTreeMap<[u16; 2], Cell>> {
        let mut cells = BTreeMap::<[u16; 2], Cell>::new();
        for s in self.terrain {
            cells
                .entry(grid.owner(s.0, true)?)
                .or_default()
                .terrain
                .push(s);
        }
        for p in self.placements {
            cells
                .entry(grid.owner([p.x, p.z], false)?)
                .or_default()
                .placements
                .push(p);
        }
        Ok(cells)
    }

    /// Produce a canonical binary snapshot in a fresh directory.
    /// Caller must verify project-specific policy before publishing.
    pub fn cook(mut self, grid: &Grid, limits: Limits, output: &Path) -> io::Result<Digest> {
        self.check(grid, limits)?;
        let routes = self.routes.take();
        let map = self.biomes.take();
        let mut cells = self.partition(grid)?;
        if map.is_some() {
            for x in 0..grid.dimensions[0] {
                for z in 0..grid.dimensions[1] {
                    cells.entry([x, z]).or_default();
                }
            }
        }
        fs::create_dir(output)?;
        let folder = output.join("staging");
        fs::create_dir(&folder)?;
        let mut index = Index {
            version: VERSION,
            grid: grid.clone(),
            biomes: map.as_ref().map(|m| m.profile.clone()),
            pages: map
                .as_ref()
                .map(|m| m.cook_surface(&folder))
                .transpose()?
                .flatten(),
            routes: if let Some(routes) = routes {
                let bytes = serde_json::to_vec(routes.as_ref())?;
                if bytes.len() > route::BYTE_LIMIT {
                    return Err(invalid("oversized route data"));
                }
                fs::write(folder.join("routes.json"), &bytes)?;
                Some(Digest::of(&bytes))
            } else {
                None
            },
            chunks: Vec::new(),
        };
        for (cell, data) in cells {
            let mut write = |layer, bytes: Vec<u8>| -> io::Result<()> {
                if !bytes.is_empty() {
                    let chunk = Chunk {
                        cell,
                        layer,
                        bytes: bytes.len(),
                        hash: Digest::of(&bytes),
                    };
                    fs::write(folder.join(chunk.filename()), bytes)?;
                    index.chunks.push(chunk);
                }
                Ok(())
            };
            let mut terrain = Vec::with_capacity(data.terrain.len() * 6);
            for ([x, z], cm) in data.terrain {
                for n in [x, z, cm] {
                    terrain.extend(n.to_le_bytes());
                }
            }
            write(Layer::Terrain, terrain)?;
            let mut placements = Vec::new();
            for p in data.placements {
                placements.extend(p.x.to_le_bytes());
                placements.extend(p.z.to_le_bytes());
                placements.extend([p.scale, p.turn, p.id.len() as u8, p.kind.len() as u8]);
                placements.extend(p.id.as_bytes());
                placements.extend(p.kind.as_bytes());
            }
            write(Layer::Placements, placements)?;
            if let Some(map) = &map {
                write(Layer::Biomes, map.encode(cell)?)?;
                write(Layer::Scatter, map.encode_scatter(cell))?;
            }
        }
        let bytes = serde_json::to_vec(&index)?;
        let revision = Digest::of(&bytes);
        fs::write(folder.join("index.json"), bytes)?;
        fs::rename(folder, output.join(revision.to_string()))?;
        fs::write(output.join("current"), format!("{revision}\n"))?;
        Ok(revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn sparse_sources_round_trip_and_verify_chunk_ownership() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "sashiko-world-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let grid = Grid {
            world: "test".into(),
            base: 7,
            origin: [-16, -16],
            dimensions: [2, 2],
            region_m: 16,
            step_m: 2,
        };
        let limits = Limits {
            samples: 3,
            placements: 2,
        };
        let layers = Layers {
            routes: None,
            biomes: None,
            terrain: vec![([-1, 0], -20), ([0, 0], 15), ([8, 8], 1)],
            placements: vec![Placement {
                id: "pine-1".into(),
                kind: "tree".into(),
                x: -1,
                z: -2,
                scale: 1,
                turn: 4,
            }],
        };
        let (first, second, source) = (root.join("one"), root.join("two"), root.join("source"));
        let draft = WorldSource {
            routes: Vec::new(),
            layers: layers.clone(),
            biomes: None,
        };
        draft.write(&source, &grid, limits)?;
        let rev = layers.clone().cook(&grid, limits, &first)?;
        let opened = Layers::open(&first, &grid, limits)?;
        assert_eq!(opened.revision, rev);
        assert_eq!(opened.layers, layers);
        assert!(opened.surface.is_none());
        let read = WorldSource::read(&source, &grid, limits)?;
        assert_eq!(read, draft);
        assert_eq!(read.layers.cook(&grid, limits, &second)?, rev);
        let bad = |dir: &Path| assert!(Layers::open(dir, &grid, limits).is_err());
        let folder = first.join(rev.to_string());
        let file = folder.join("1-1-terrain.bin");
        let bytes = fs::read(&file)?;
        assert_eq!(bytes.len(), 12);
        for corrupt in [vec![0; 12], vec![0; 11], vec![0; 13]] {
            fs::write(&file, corrupt)?;
            bad(&first);
        }
        fs::remove_file(&file)?;
        bad(&first);
        fs::write(&file, bytes)?;
        let mut index: Index = serde_json::from_slice(&fs::read(folder.join("index.json"))?)?;
        for version in [VERSION + 1, VERSION] {
            index.version = version;
            if version == VERSION {
                let chunk = index
                    .chunks
                    .iter_mut()
                    .find(|c| c.filename() == "1-1-terrain.bin")
                    .unwrap();
                chunk.cell = [1, 0];
                fs::rename(&file, folder.join(chunk.filename()))?;
            }
            let bytes = serde_json::to_vec(&index)?;
            let rev = Digest::of(&bytes).to_string();
            fs::write(folder.join("index.json"), bytes)?;
            fs::write(first.join("current"), &rev)?;
            let new = first.join(&rev);
            fs::rename(&folder, &new)?;
            bad(&first);
            fs::rename(new, &folder)?;
        }
        fs::rename(source.join("1-1"), source.join("1-0"))?;
        assert!(WorldSource::read(&source, &grid, limits).is_err());
        let mut duplicate = layers.clone();
        duplicate.placements.push(layers.placements[0].clone());
        assert!(
            duplicate
                .cook(&grid, limits, &root.join("duplicate"))
                .is_err()
        );
        let empty = root.join("empty");
        Layers::default().cook(&grid, limits, &empty)?;
        assert_eq!(
            Layers::open(&empty, &grid, limits)?.layers,
            Layers::default()
        );
        fs::remove_dir_all(root)
    }
}
