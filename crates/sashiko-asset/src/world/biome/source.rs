use super::*;
use std::{fs, path::Path};

pub type Point = [i16; 2];
pub type Values = BTreeMap<String, f32>;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Paint {
    pub biome: String,
    pub strength: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialPaint {
    pub material: String,
    pub strength: f32,
}

/// Keep IDs exact in text tools that represent JSON numbers as doubles.
pub fn parse_id(id: &str) -> io::Result<u64> {
    if id.len() != 16
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid(
            "expected a 16-digit lowercase hexadecimal generated ID",
        ));
    }
    u64::from_str_radix(id, 16).map_err(invalid)
}

/// Exclusions retain the last position for ownership. Pins retain their
/// transform in world metres independently of subsequent density changes.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum InstanceEdit {
    Exclude {
        rule: String,
        xz: [f32; 2],
    },
    Pin {
        rule: String,
        xz: [f32; 2],
        yaw: f32,
        scale: f32,
    },
}

impl InstanceEdit {
    pub fn rule(&self) -> &str {
        match self {
            Self::Exclude { rule, .. } | Self::Pin { rule, .. } => rule,
        }
    }
    pub fn xz(&self) -> [f32; 2] {
        match self {
            Self::Exclude { xz, .. } | Self::Pin { xz, .. } => *xz,
        }
    }
    fn cell(&self, grid: &Grid) -> io::Result<[u16; 2]> {
        grid.region(self.xz())
            .ok_or_else(|| invalid("instance override outside world"))
    }
}

/// Sparse, global lattice points. Partitioning belongs to I/O only, so a
/// brush across a seam cannot acquire two owners for one sample.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellEdits {
    pub environment: BTreeMap<Point, Values>,
    pub biomes: BTreeMap<Point, Paint>,
    pub materials: BTreeMap<Point, MaterialPaint>,
    pub density: BTreeMap<Point, Values>,
    pub instances: BTreeMap<u64, InstanceEdit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BiomeSource {
    pub catalog: BiomeCatalog,
    pub definitions: BTreeMap<String, BiomeDefinition>,
    pub edits: CellEdits,
}

const FILE_LIMIT: usize = 16 << 20;

fn load<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
    serde_json::from_slice(&bounded(path, FILE_LIMIT)?)
        .map_err(|e| invalid(format!("{}: {e}", path.display())))
}

fn read_layer<T: serde::de::DeserializeOwned>(
    path: &Path,
    grid: &Grid,
    cell: [u16; 2],
    data: &mut BTreeMap<Point, T>,
) -> io::Result<()> {
    for (point, value) in load::<Vec<(Point, T)>>(path)? {
        if grid.owner(point, true)? != cell || data.insert(point, value).is_some() {
            return Err(invalid(format!(
                "wrong owner or duplicate point {point:?} in {}",
                path.display()
            )));
        }
    }
    Ok(())
}

impl CellEdits {
    pub(crate) fn read_layer(
        &mut self,
        name: &str,
        path: &Path,
        grid: &Grid,
        cell: [u16; 2],
    ) -> io::Result<()> {
        match name {
            "environment.json" => read_layer(path, grid, cell, &mut self.environment),
            "biomes.json" => read_layer(path, grid, cell, &mut self.biomes),
            "materials.json" => read_layer(path, grid, cell, &mut self.materials),
            "overrides.json" => read_layer(path, grid, cell, &mut self.density),
            "generated.json" => {
                for (key, edit) in load::<Vec<(String, InstanceEdit)>>(path)? {
                    let id = parse_id(&key)?;
                    if edit.cell(grid)? != cell || self.instances.insert(id, edit).is_some() {
                        return Err(invalid(format!(
                            "wrong owner or duplicate generated ID {key}"
                        )));
                    }
                }
                Ok(())
            }
            _ => Err(invalid(format!("unexpected layer {}", path.display()))),
        }
    }

    pub(super) fn validate(&self, source: &BiomeSource, grid: &Grid) -> io::Result<()> {
        if self.instances.len() > super::super::scatter::MAX_GENERATED {
            return Err(invalid("instance override budget exceeded"));
        }
        for (id, edit) in &self.instances {
            edit.cell(grid)?;
            if source
                .catalog
                .rules
                .get(edit.rule())
                .is_none_or(|r| r.ground_cover)
            {
                return Err(invalid(format!(
                    "unknown or ground cover rule for {id:016x}"
                )));
            }
            if let InstanceEdit::Pin { yaw, scale, .. } = edit
                && (!(0.0..=std::f32::consts::TAU).contains(yaw)
                    || *scale <= 0.
                    || !scale.is_finite())
            {
                return Err(invalid(format!("invalid transform for {id:016x}")));
            }
        }
        for (&p, values) in &self.environment {
            grid.owner(p, true)?;
            if values.is_empty()
                || values
                    .iter()
                    .any(|(k, v)| !source.catalog.fields.contains_key(k) || !v.is_finite())
            {
                return Err(invalid(format!("invalid environment at {p:?}")));
            }
        }
        for (&p, paint) in &self.biomes {
            grid.owner(p, true)?;
            if !source.definitions.contains_key(&paint.biome)
                || !(0.0..=1.0).contains(&paint.strength)
            {
                return Err(invalid(format!("invalid biome paint at {p:?}")));
            }
        }
        for (&p, paint) in &self.materials {
            grid.owner(p, true)?;
            if !source.catalog.materials.contains(&paint.material)
                || !(0.0..=1.0).contains(&paint.strength)
            {
                return Err(invalid(format!("invalid surface paint at {p:?}")));
            }
        }
        for (&p, values) in &self.density {
            grid.owner(p, true)?;
            if values.is_empty()
                || values.iter().any(|(k, v)| {
                    !source.catalog.rules.contains_key(k) || !(0.0..=100.).contains(v)
                })
            {
                return Err(invalid(format!("invalid density at {p:?}")));
            }
        }
        Ok(())
    }
}

fn write_layer<T: Serialize>(
    grid: &Grid,
    root: &Path,
    name: &str,
    data: &BTreeMap<Point, T>,
) -> io::Result<()> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (&p, v) in data {
        groups.entry(grid.owner(p, true)?).or_default().push((p, v));
    }
    write_groups(root, name, groups)
}

fn write_groups<T: Serialize>(
    root: &Path,
    name: &str,
    groups: BTreeMap<[u16; 2], Vec<T>>,
) -> io::Result<()> {
    for ([x, z], points) in groups {
        let dir = root.join(format!("{x}-{z}"));
        fs::create_dir_all(&dir)?;
        let rows: Vec<_> = points
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<_, _>>()?;
        fs::write(dir.join(name), format!("[\n  {}\n]\n", rows.join(",\n  ")))?;
    }
    Ok(())
}

impl BiomeSource {
    pub(crate) fn read(root: &Path, edits: CellEdits, grid: &Grid) -> io::Result<Self> {
        let dir = root.join("biomes");
        let mut definitions = BTreeMap::new();
        let mut catalog = None;
        for file in fs::read_dir(&dir)? {
            let file = file?;
            let path = file.path();
            let name = file
                .file_name()
                .into_string()
                .map_err(|_| invalid("invalid biome path"))?;
            if !file.file_type()?.is_file() || !name.ends_with(".json") {
                return Err(invalid(format!("invalid biome source {name}")));
            }
            if name == "catalog.json" {
                catalog = Some(load(&path)?);
            } else {
                definitions.insert(name[..name.len() - 5].to_owned(), load(&path)?);
            }
        }
        let source = Self {
            catalog: catalog.ok_or_else(|| invalid("missing biomes/catalog.json"))?,
            definitions,
            edits,
        };
        source.validate(grid)?;
        Ok(source)
    }

    pub fn validate(&self, grid: &Grid) -> io::Result<()> {
        self.resolve()?;
        self.edits.validate(self, grid)
    }

    /// Called only while creating a fresh staging tree.
    pub(crate) fn write(&self, grid: &Grid, root: &Path) -> io::Result<()> {
        use super::super::cook::json;
        self.validate(grid)?;
        let dir = root.join("biomes");
        fs::create_dir(&dir)?;
        json(&dir.join("catalog.json"), &self.catalog)?;
        for (name, def) in &self.definitions {
            json(&dir.join(format!("{name}.json")), def)?;
        }
        write_layer(grid, root, "environment.json", &self.edits.environment)?;
        write_layer(grid, root, "materials.json", &self.edits.materials)?;
        write_layer(grid, root, "biomes.json", &self.edits.biomes)?;
        write_layer(grid, root, "overrides.json", &self.edits.density)?;
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (id, edit) in &self.edits.instances {
            groups
                .entry(edit.cell(grid)?)
                .or_default()
                .push((format!("{id:016x}"), edit));
        }
        write_groups(root, "generated.json", groups)
    }
}
