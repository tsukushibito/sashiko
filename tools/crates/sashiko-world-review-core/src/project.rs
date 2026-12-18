use crate::{Digest, Operation, Result, Viewpoint, invalid};
use sashiko_asset::world::{BiomeMap, Grid, Layers, Limits, Placement};
use sashiko_world_cook::WorldSource;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The application supplies all paths that could change the working tree.
/// Neither review files nor prompts select an executable or load plug-ins.
#[derive(Clone)]
pub struct Project {
    pub root: PathBuf,
    pub game: PathBuf,
    pub title: &'static str,
    pub kinds: &'static [&'static str],
    pub masked_kinds: &'static [&'static str],
    pub viewpoint: Viewpoint,
    pub grid: Grid,
    pub limits: Limits,
    pub terrain: sashiko_world_cook::TerrainRules,
    pub edit: fn(WorldSource, Option<&BiomeMap>, &[Operation]) -> Result<WorldSource>,
    pub bake: fn(&WorldSource) -> Result<Layers>,
    /// Optional derived asset cook after verification and before the active
    /// pointer moves. Headless source comparisons do not need art assets.
    pub prepare_assets: Option<fn(&Path, &sashiko_asset::world::Snapshot) -> Result<()>>,
    pub positions: fn(&Layers) -> Result<Vec<[f32; 3]>>,
}

#[derive(Serialize)]
pub struct Report {
    pub revision: Digest,
    pub grid: Grid,
    pub samples: usize,
    pub placements: Vec<Placement>,
    pub positions: Vec<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impact: Option<crate::Impact>,
    pub earthworks: Option<crate::survey::Earthworks>,
}

impl Project {
    pub fn source(&self) -> PathBuf {
        self.game.join("world")
    }
    pub(crate) fn transaction(&self) -> PathBuf {
        self.game.join(".world-transaction")
    }
    pub(crate) fn source_lock(&self) -> Result<crate::storage::FileLock> {
        crate::storage::lock(&self.game.join(".world.sashiko-edit.lock"))
    }
    pub fn verify(&self, root: &Path) -> Result<Digest> {
        let snapshot = Layers::open(root, &self.grid, self.limits)?;
        snapshot.verify_pages()?;
        (self.positions)(&snapshot.layers)?;
        Ok(snapshot.revision)
    }
    /// Produce a new, self-contained pair and check both round trips before use.
    pub fn compile(&self, source: &Path, output: &Path, ops: &[Operation]) -> Result<Report> {
        self.compile_version(source, output, ops, None)
    }

    pub(crate) fn compile_version(
        &self,
        source: &Path,
        output: &Path,
        ops: &[Operation],
        reference: Option<&Layers>,
    ) -> Result<Report> {
        let draft = WorldSource::read(source, &self.grid, self.limits)?;
        // A review already owns a checked immutable cook. Standalone calls
        // with operations can resolve their baseline from the input alone.
        let cooked;
        let original = if reference.is_none() && !ops.is_empty() {
            cooked = (self.bake)(&draft)?;
            Some(&cooked)
        } else {
            reference
        };
        let draft = (self.edit)(draft, original.and_then(|o| o.biomes.as_deref()), ops)?;
        let layers = (self.bake)(&draft)?;
        fs::create_dir(output)?;
        let (text, binary) = (output.join("source"), output.join("world"));
        draft.write(&text, &self.grid, self.limits)?;
        let revision = sashiko_world_cook::cook(layers.clone(), &self.grid, self.limits, &binary)?;
        let decoded = Layers::open(&binary, &self.grid, self.limits)?;
        decoded.verify_pages()?;
        if decoded.revision != revision
            || decoded.layers != layers
            || WorldSource::read(&text, &self.grid, self.limits)? != draft
        {
            return Err(invalid("world round trip mismatch"));
        }
        let positions = (self.positions)(&layers)?;
        let impact = original
            .and_then(|o| o.biomes.as_deref())
            .zip(layers.biomes.as_deref())
            .map(|(base, map)| crate::Impact::compare(base, map, ops))
            .transpose()?;
        let earthworks = original
            .map(|base| crate::survey::Earthworks::compare(self, base, &layers))
            .transpose()?;
        Ok(Report {
            earthworks,
            impact,
            revision,
            grid: self.grid.clone(),
            samples: layers.terrain.len(),
            placements: layers.placements,
            positions,
        })
    }
}
