//! Atomic pointer for a bounded-memory terrain bake. A failure may leave
//! content-addressed objects, but never changes an active revision.
use super::*;
#[cfg(test)]
mod tests;
use sashiko_asset::terrain::atlas::{ATLAS_CURRENT, AtlasIndex};
use sashiko_terrain::{TerrainGrid, TileId, atlas::AtlasLayout};
use sashiko_world_cook::terrain_pages::atlas::{
    AtlasRocks, LandscapeSectors, SectorSource, cook_atlas,
};

/// Stream the surface of a solved landscape without rerunning erosion,
/// scatter or the road brushes on each side of a sector boundary.
pub fn publish_landscape(
    root: &Path,
    base: Option<Digest>,
    cook: &sashiko_world_cook::terrain::TerrainCook,
) -> Result<Publication> {
    let sectors = LandscapeSectors::new(cook)?;
    let source = Digest::of(&serde_json::to_vec(cook.document())?);
    publish_bound(
        root,
        base,
        Some(source),
        sectors.layout(),
        sectors.rocks(),
        |id, g| sectors.read(id, g),
    )
}

pub fn publish(
    root: &Path,
    base: Option<Digest>,
    layout: AtlasLayout,
    rocks: Option<&AtlasRocks>,
    read: impl FnMut(TileId, TerrainGrid) -> Result<SectorSource>,
) -> Result<Publication> {
    publish_bound(root, base, None, layout, rocks, read)
}
fn publish_bound(
    root: &Path,
    base: Option<Digest>,
    document: Option<Digest>,
    layout: AtlasLayout,
    rocks: Option<&AtlasRocks>,
    read: impl FnMut(TileId, TerrainGrid) -> Result<SectorSource>,
) -> Result<Publication> {
    fs::create_dir_all(root.join("objects"))?;
    fs::create_dir_all(root.join("revisions"))?;
    let _lock = lock(&root.join("terrain.lock"))?;
    let current = if root.join(ATLAS_CURRENT).try_exists()? {
        Some(AtlasIndex::open(root)?.revision())
    } else {
        None
    };
    if base != current {
        return Err(invalid("atlas base changed"));
    }
    let store = ObjectStore::new(root);
    let mut written = 0;
    let mut bytes = 0;
    let index = cook_atlas(layout, rocks, read, |page, data| {
        let file = root.join("objects").join(page.hash.to_string());
        if !file.try_exists()? {
            atomic(&file, data)?;
            written += 1;
            bytes += page.size;
        }
        // Check every new or reused payload through the normal reader.
        store.load(&page)?;
        Ok(())
    })?;
    let index = if let Some(d) = document {
        index.with_document(d)
    } else {
        index
    };
    let revision = index.revision();
    if serde_json::to_vec_pretty(&index)?.len() + 1 > MAX_INDEX {
        return Err(invalid("atlas catalog too large to load"));
    }
    write(&root.join("revisions").join(revision.to_string()), &index)?;
    write(&root.join(ATLAS_CURRENT), &revision)?;
    Ok(Publication {
        revision,
        written,
        bytes,
    })
}
