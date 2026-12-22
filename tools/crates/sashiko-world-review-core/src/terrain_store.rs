//! Publish a verified immutable revision with a single atomic pointer swap.
//! A delta includes only content not present in the exact base revision.
use crate::{
    Digest, Result, invalid,
    storage::{atomic, lock, write},
};
use sashiko_asset::{
    ObjectStore,
    terrain::{CURRENT, MAX_INDEX, TerrainIndex},
    world::bounded,
};
use sashiko_world_cook::terrain_pages::TerrainBuild;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, io, path::Path};
pub mod atlas;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    base: Option<Digest>,
    target: Digest,
    index: TerrainIndex,
}

#[derive(Debug)]
pub struct Publication {
    pub revision: Digest,
    pub written: usize,
    pub bytes: u64,
}

fn current(root: &Path) -> Result<Option<TerrainIndex>> {
    match fs::symlink_metadata(root.join(CURRENT)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
        Ok(_) => TerrainIndex::open(root).map(Some),
    }
}

fn require(root: &Path, base: Option<Digest>) -> Result<Option<TerrainIndex>> {
    let active = current(root)?;
    if active.as_ref().map(TerrainIndex::revision) != base {
        return Err(invalid("terrain base changed"));
    }
    Ok(active)
}

fn install(
    root: &Path,
    index: &TerrainIndex,
    base: Option<Digest>,
    mut load: impl FnMut(usize) -> Result<Vec<u8>>,
) -> Result<Publication> {
    index.check()?;
    if serde_json::to_vec_pretty(&index)?.len() + 1 > MAX_INDEX {
        return Err(invalid("terrain catalog too large to load"));
    }
    fs::create_dir_all(root.join("objects"))?;
    fs::create_dir_all(root.join("revisions"))?;
    let _lock = lock(&root.join("terrain.lock"))?;
    require(root, base)?;
    let mut info = Publication {
        revision: index.revision(),
        written: 0,
        bytes: 0,
    };
    for (i, page) in index.objects().enumerate() {
        let path = root.join("objects").join(page.hash.to_string());
        if path.try_exists()? {
            continue;
        }
        let data = load(i)?;
        if sashiko_asset::BlobRef::of(&data) != *page {
            return Err(invalid("invalid terrain page payload"));
        }
        atomic(&path, &data)?;
        info.written += 1;
        info.bytes += page.size;
    }
    // Read back even reused pages before the only change visible to readers.
    index.verify(&ObjectStore::new(root))?;
    write(
        &root.join("revisions").join(info.revision.to_string()),
        index,
    )?;
    write(&root.join(CURRENT), &info.revision)?;
    Ok(info)
}

pub fn publish(root: &Path, build: &TerrainBuild, base: Option<Digest>) -> Result<Publication> {
    install(root, build.index(), base, |i| {
        build
            .page(i)
            .ok_or_else(|| invalid("missing terrain build page"))
    })
}

/// The patch directory must be new. Write the manifest last so an interrupted
/// export cannot be mistaken for an installable delta.
pub fn export(
    root: &Path,
    dest: &Path,
    base: Option<Digest>,
    target: Digest,
) -> Result<Publication> {
    let index = TerrainIndex::read(root, target)?;
    let store = ObjectStore::new(root);
    index.verify(&store)?;
    let mut seen = BTreeSet::new();
    if let Some(from) = base {
        for page in TerrainIndex::read(root, from)?.objects() {
            seen.insert(page.hash);
        }
    }
    fs::create_dir(dest)?;
    fs::create_dir(dest.join("objects"))?;
    let mut result = Publication {
        revision: target,
        written: 0,
        bytes: 0,
    };
    for page in index.objects() {
        if seen.insert(page.hash) {
            let data = store.load(page)?;
            atomic(&dest.join("objects").join(page.hash.to_string()), &data)?;
            result.written += 1;
            result.bytes += page.size;
        }
    }
    write(
        &dest.join("patch.json"),
        &Patch {
            base,
            target,
            index,
        },
    )?;
    Ok(result)
}

pub fn import(root: &Path, patch: &Path) -> Result<Publication> {
    let m: Patch = serde_json::from_slice(&bounded(&patch.join("patch.json"), MAX_INDEX)?)?;
    m.index.check()?;
    if m.index.revision() != m.target {
        return Err(invalid("invalid terrain patch revision"));
    }
    let store = ObjectStore::new(patch);
    let refs: Vec<_> = m.index.objects().collect();
    install(root, &m.index, m.base, |i| {
        Ok(store.load(refs[i])?.to_vec())
    })
}

pub fn rollback(root: &Path, expected: Digest, target: Digest) -> Result<()> {
    let _lock = lock(&root.join("terrain.lock"))?;
    require(root, Some(expected))?;
    TerrainIndex::read(root, target)?.verify(&ObjectStore::new(root))?;
    write(&root.join(CURRENT), &target)
}

#[cfg(test)]
mod tests;
