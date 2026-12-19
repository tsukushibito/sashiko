//! Prepare immutable page references. Publishing and locking live outside the
//! cook, so callers can preview without mutating an installed package.
use crate::terrain::{TerrainCook, TerrainDocument};
use sashiko_asset::{
    BlobRef, Digest,
    terrain::{TerrainIndex, encode},
};
use sashiko_terrain::TerrainSnapshot;
use std::{io, sync::Arc};

pub struct TerrainBuild {
    surface: TerrainSnapshot,
    index: TerrainIndex,
    encoded: usize,
}

impl TerrainBuild {
    pub fn new(cook: &TerrainCook, prior: Option<&Self>) -> io::Result<Self> {
        Self::prepare(cook.document(), cook.surface(), prior)
    }
    /// Also accepts the post-drainage surface at the same grid resolution.
    pub fn prepare(
        doc: &TerrainDocument,
        surface: &TerrainSnapshot,
        prior: Option<&Self>,
    ) -> io::Result<Self> {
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
        let index = TerrainIndex::new(surface.grid(), document, pages)?;
        Ok(Self {
            surface: surface.clone(),
            index,
            encoded,
        })
    }
    pub fn index(&self) -> &TerrainIndex {
        &self.index
    }
    pub fn encoded_count(&self) -> usize {
        self.encoded
    }
    pub fn page(&self, i: usize) -> Option<Vec<u8>> {
        self.surface.tiles().get(i).map(|t| encode(t))
    }
}
