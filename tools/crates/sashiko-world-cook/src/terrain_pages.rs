//! Prepare immutable page references. Publishing and locking live outside the
//! cook, so callers can preview without mutating an installed package.
use crate::terrain::TerrainCook;
use sashiko_asset::{
    BlobRef, Digest,
    terrain::{TerrainIndex, encode},
};
use sashiko_terrain::TerrainSnapshot;
use std::{io, sync::Arc};
pub mod atlas;
mod formations;

pub struct TerrainBuild {
    surface: TerrainSnapshot,
    index: TerrainIndex,
    encoded: usize,
    images: Vec<std::path::PathBuf>,
    extra: Vec<formations::Payload>,
    shared: Option<Arc<formations::Shared>>,
}

impl TerrainBuild {
    pub fn new(cook: &TerrainCook, prior: Option<&Self>) -> io::Result<Self> {
        Self::assemble(cook.document(), cook.prepared()?, Some(cook), prior)
    }
    /// Staged recipes transport the prepared bed, but not erosion history.
    /// Derive geology only when requested and check the entire cached surface.
    pub fn from_parts(
        doc: &crate::terrain::TerrainDocument,
        prepared: &crate::terrain::PreparedTerrain,
    ) -> io::Result<Self> {
        let physical = doc
            .bedrock
            .as_ref()
            .map(|_| TerrainCook::new(doc.clone()))
            .transpose()?;
        if physical
            .as_ref()
            .is_some_and(|c| c.surface().tiles() != prepared.detail.base().tiles())
        {
            return Err(crate::invalid(
                "staged surface differs from geological model",
            ));
        }
        Self::assemble(doc, prepared, physical.as_ref(), None)
    }
    fn assemble(
        doc: &crate::terrain::TerrainDocument,
        prepared: &crate::terrain::PreparedTerrain,
        cook: Option<&TerrainCook>,
        prior: Option<&Self>,
    ) -> io::Result<Self> {
        let surface = prepared.detail.base();
        doc.validate()?;
        if surface.grid() != doc.recipe.grid {
            return Err(crate::invalid("terrain recipe grid mismatch"));
        }
        let document = Digest::of(&serde_json::to_vec(doc)?);
        let prior = prior.filter(|p| p.surface.grid() == surface.grid());
        let mut encoded = 0;
        let pages = surface
            .tiles()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if let Some(p) = prior
                    && Arc::ptr_eq(&p.surface.tiles()[i], t)
                {
                    return p.index.pages()[i];
                }
                encoded += 1;
                BlobRef::of(&encode(t))
            })
            .collect();

        let mut extra = Vec::new();
        let mut record = |bytes| formations::record(&mut extra, bytes);
        let detail = surface
            .grid()
            .tiles()
            .map(|id| record(prepared.detail.tile(id).unwrap().encode()))
            .collect();
        let water = if let Some(w) = &prepared.pools {
            Some([
                record(serde_json::to_vec(w.map().as_ref())?),
                record(w.encode()),
            ])
        } else {
            None
        };
        let (formations, shared) = formations::encode(&mut extra, cook, prior)?;
        let resources = sashiko_asset::terrain::TerrainResources {
            formations,
            uptake: [1.; 2],
            palette: doc.palette.clone(),
            scene: doc.scene.clone(),
            detail,
            water,
            maps: Default::default(),
            vegetation: Default::default(),
        };
        let index = TerrainIndex::new(surface.grid(), document, pages, resources)?;
        Ok(Self {
            surface: surface.clone(),
            index,
            encoded,
            extra,
            shared,
            images: vec![],
        })
    }
    pub fn attach(&mut self, root: &std::path::Path) -> io::Result<()> {
        use sashiko_asset::terrain::GROUND_MAPS;
        let mut res = self.index.resources().clone();
        let mut images = std::collections::BTreeMap::new();
        let response = root.join("response.json");
        if response.try_exists()? {
            res.uptake = serde_json::from_slice(&std::fs::read(response)?)?;
        }
        for key in GROUND_MAPS.into_iter().chain(["palette.json"]) {
            let path = root.join(key);
            if key == "palette.json" {
                if !path.try_exists()? {
                    continue;
                }
                if serde_json::from_slice::<sashiko_terrain::GroundPalette>(&std::fs::read(&path)?)?
                    != res.palette
                {
                    return Err(crate::invalid("source and cooked palettes differ"));
                }
                continue;
            }
            let bytes = std::fs::read(&path)?;
            res.maps.insert(key.to_owned(), BlobRef::of(&bytes));
            images.insert(key, path);
        }
        self.index = TerrainIndex::new(
            self.index.grid(),
            self.index.document(),
            self.index.pages().to_vec(),
            res,
        )?;
        self.images = images.into_values().collect();
        Ok(())
    }
    pub fn vegetation(&mut self, root: &std::path::Path) -> io::Result<()> {
        let mut res = self.index.resources().clone();
        self.images.truncate(res.maps.len());
        for key in sashiko_asset::terrain::plant_files(&res.scene) {
            let path = root.join(&key);
            res.vegetation
                .insert(key, BlobRef::of(&std::fs::read(&path)?));
            self.images.push(path);
        }
        self.index = TerrainIndex::new(
            self.index.grid(),
            self.index.document(),
            self.index.pages().to_vec(),
            res,
        )?;
        Ok(())
    }
    pub fn index(&self) -> &TerrainIndex {
        &self.index
    }
    pub fn encoded_count(&self) -> usize {
        self.encoded
    }
    pub fn page(&self, i: usize) -> Option<Vec<u8>> {
        if i < self.surface.tiles().len() {
            Some(encode(&self.surface.tiles()[i]))
        } else {
            let k = i - self.surface.tiles().len();
            if k < self.extra.len() {
                Some(self.extra[k].bytes().to_vec())
            } else {
                std::fs::read(self.images.get(k - self.extra.len())?).ok()
            }
        }
    }
}
