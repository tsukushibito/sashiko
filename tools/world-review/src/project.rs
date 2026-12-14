use crate::{Digest, Operation, Result, Viewpoint, invalid};
use sashiko::asset::world::{Grid, Layers, Limits, Placement};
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
    pub edit: fn(&Layers, &[Operation]) -> Result<Layers>,
    pub positions: fn(&Layers) -> Result<Vec<[f32; 3]>>,
}

#[derive(Serialize)]
pub struct Report {
    pub revision: Digest,
    pub grid: Grid,
    pub samples: usize,
    pub placements: Vec<Placement>,
    pub positions: Vec<[f32; 3]>,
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
        let (revision, layers) = Layers::open(root, &self.grid, self.limits)?;
        (self.positions)(&layers)?;
        Ok(revision)
    }
    /// Produce a new, self-contained pair and check both round trips before use.
    pub fn compile(&self, source: &Path, output: &Path, ops: &[Operation]) -> Result<Report> {
        let base = Layers::source(source, &self.grid, self.limits)?;
        let layers = (self.edit)(&base, ops)?;
        fs::create_dir(output)?;
        let (text, binary) = (output.join("source"), output.join("world"));
        let revision = layers
            .clone()
            .cook(&self.grid, self.limits, &binary, Some(&text))?;
        let (loaded, decoded) = Layers::open(&binary, &self.grid, self.limits)?;
        if loaded != revision
            || decoded != layers
            || Layers::source(&text, &self.grid, self.limits)? != layers
        {
            return Err(invalid("world round trip mismatch"));
        }
        let positions = (self.positions)(&layers)?;
        Ok(Report {
            revision,
            grid: self.grid.clone(),
            samples: layers.terrain.len(),
            placements: layers.placements,
            positions,
        })
    }
}
