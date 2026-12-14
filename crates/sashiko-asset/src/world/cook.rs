//! Authoring-only I/O. Both outputs are built in new directories. Publishing
//! a verified generation is a separate operation owned by the review tool.
use super::*;
use std::{collections::BTreeMap, fs};

#[derive(Default)]
struct Cell {
    terrain: Vec<Sample>,
    placements: Vec<Placement>,
}

fn json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let mut data = serde_json::to_vec_pretty(value)?;
    data.push(b'\n');
    fs::write(path, data)
}

impl Layers {
    /// Read sparse source directories. A missing layer means an empty layer.
    /// Reject unknown files so a typo cannot silently erase a region.
    pub fn source(root: &Path, grid: &Grid, limits: Limits) -> io::Result<Self> {
        let source: Grid = serde_json::from_slice(&bounded(&root.join("world.json"), 65536)?)?;
        if source != *grid {
            return Err(invalid("source belongs to another project or base"));
        }
        let mut layers = Self::default();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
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
                let bytes = bounded(&file.path(), 16 << 20)?;
                if file.file_name() == "terrain.json" {
                    for sample in serde_json::from_slice::<Vec<Sample>>(&bytes)? {
                        if grid.owner(sample.0, true)? != cell
                            || layers.terrain.len() == limits.samples
                        {
                            return Err(invalid(format!("terrain address or capacity in {name}")));
                        }
                        layers.terrain.push(sample);
                    }
                } else if file.file_name() == "placements.json" {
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
                    return Err(invalid(format!(
                        "unexpected layer {}",
                        file.path().display()
                    )));
                }
            }
        }
        layers.check(grid, limits)?;
        Ok(layers)
    }

    /// Produce a canonical binary snapshot and, optionally, matching text
    /// sources. Caller must verify project-specific policy before publishing.
    pub fn cook(
        mut self,
        grid: &Grid,
        limits: Limits,
        output: &Path,
        source: Option<&Path>,
    ) -> io::Result<Digest> {
        self.check(grid, limits)?;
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
        if let Some(root) = source {
            fs::create_dir(root)?;
            json(&root.join("world.json"), grid)?;
        }
        fs::create_dir(output)?;
        let folder = output.join("staging");
        fs::create_dir(&folder)?;
        let mut index = Index {
            version: VERSION,
            grid: grid.clone(),
            chunks: Vec::new(),
        };
        for (cell, data) in cells {
            if let Some(root) = source {
                let dir = root.join(format!("{}-{}", cell[0], cell[1]));
                fs::create_dir(&dir)?;
                if !data.terrain.is_empty() {
                    // One line per point keeps diffs local on a sculpted patch.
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
        let rev = layers.clone().cook(&grid, limits, &first, Some(&source))?;
        assert_eq!(Layers::open(&first, &grid, limits)?, (rev, layers.clone()));
        let read = Layers::source(&source, &grid, limits)?;
        assert_eq!(read, layers);
        assert_eq!(read.cook(&grid, limits, &second, None)?, rev);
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
        assert!(Layers::source(&source, &grid, limits).is_err());
        let mut duplicate = layers.clone();
        duplicate.placements.push(layers.placements[0].clone());
        assert!(
            duplicate
                .cook(&grid, limits, &root.join("duplicate"), None)
                .is_err()
        );
        let empty = root.join("empty");
        Layers::default().cook(&grid, limits, &empty, None)?;
        assert_eq!(Layers::open(&empty, &grid, limits)?.1, Layers::default());
        fs::remove_dir_all(root)
    }
}
