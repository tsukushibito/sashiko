//! Resolve existing placement rules into the engine's forest cook. All
//! grouping, page layout, budgets and screen-space decisions belong to Sashiko.
use super::{Digest, Layout};
use crate::valley::{Prop, cell, trees};
use sashiko::asset::forest::{Archive, Cook, Domain, Instance, Prototype};
use sashiko::vegetation::{
    cooked::tree::{self as catalog, PrototypeId},
    model::Canopy,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) const SCAN: usize = catalog::COUNT;

pub(super) fn identity(text: &str) -> u64 {
    u64::from_le_bytes(
        Digest::of(text.as_bytes()).to_bytes()[..8]
            .try_into()
            .unwrap(),
    )
}

pub(crate) fn authored_id(layout: &Layout, i: usize) -> u64 {
    let item = layout.items()[i];
    layout
        .landscape
        .as_ref()
        .and_then(|s| s.authored.iter().find(|(p, _)| *p == item))
        .map(|&(_, id)| id)
        .unwrap_or_else(|| u64::from(item.x as u16) << 16 | u64::from(item.z as u16))
}

pub(crate) fn read(assets: &Path, key: &str) -> io::Result<(Canopy, Prototype)> {
    let path = assets.join(format!("{key}.canopy"));
    if path.metadata()?.len() > 2_000_000 {
        return Err(io::Error::other("oversized tree canopy"));
    }
    let bytes = fs::read(path)?;
    let canopy = Canopy::decode(&bytes).map_err(io::Error::other)?;
    let pr = Prototype {
        center: canopy.center.into(),
        size: canopy.size,
        digest: Digest::of(&bytes),
    };
    Ok((canopy, pr))
}

pub(crate) fn prototypes(assets: &Path) -> io::Result<Vec<Prototype>> {
    PrototypeId::all()
        .map(|id| id.key())
        .chain(["quiver".to_string()])
        .map(|k| read(assets, &k).map(|(_, p)| p))
        .collect()
}

pub(crate) fn path(assets: &Path, revision: Digest) -> PathBuf {
    assets.join(format!("{revision}.forest"))
}

pub(crate) fn bake(
    layout: &Layout,
    revision: Digest,
    prototypes: &[Prototype],
    previous: Option<&mut Archive>,
) -> io::Result<Cook> {
    let mut forest = Vec::new();
    for i in 0..25 {
        for prop in layout.scenery(cell(i)) {
            if matches!(prop.kind, Prop::Fir | Prop::Tree) {
                forest.push(Instance {
                    id: prop.id,
                    authored: false,
                    prototype: prop.tree.map_or(SCAN, |t| t.prototype.index()) as u32,
                    root: prop.position.into(),
                    scale: prop.size.into(),
                    yaw: prop.yaw,
                    members: 1,
                });
            }
        }
    }
    for (i, &item) in layout.items().iter().enumerate() {
        let prototype = match item.prop {
            Prop::Tree => SCAN,
            Prop::Fir => trees::AUTHORED_FIR.index(),
            _ => continue,
        };
        forest.push(Instance {
            id: authored_id(layout, i),
            authored: true,
            prototype: prototype as u32,
            root: layout.position(item).into(),
            scale: item.size().into(),
            yaw: item.yaw(),
            members: 1,
        });
    }
    domain().cook(revision, prototypes, &forest, previous)
}

fn domain() -> Domain {
    let g = super::grid();
    Domain {
        origin: g.origin.map(|v| v as f32),
        side: f32::from(g.region_m) * f32::from(g.dimensions[0]),
    }
}

#[cfg(feature = "desktop")]
pub(crate) fn open(folder: &Path, layout: &Layout, revision: Digest) -> io::Result<Archive> {
    let path = path(folder, revision);
    if layout.original() && path.try_exists()? {
        Archive::open(&path, revision)
    } else {
        // A staged review or an editor layout may have no companion file.
        let data = bake(layout, revision, &prototypes(folder)?, None)?;
        Archive::from_bytes(data.bytes, revision)
    }
}

#[cfg(feature = "visual-qa")]
pub(crate) fn object(t: Instance) -> String {
    let source = if t.authored { "authored" } else { "generated" };
    if t.members == 1 {
        return format!("forest/{source}/{}", t.id);
    }
    // A representative can recur at different spatial resolutions.
    let shape = t
        .root
        .into_iter()
        .chain(t.scale)
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    format!(
        "forest/stand/{source}/{}/{}/{}",
        t.id,
        t.members,
        Digest::of(&shape)
    )
}

#[cfg(feature = "visual-qa")]
pub(crate) fn sources(folder: &Path, layout: &Layout, out: &Path) -> sashiko_qa_core::Result<()> {
    let revision = layout
        .landscape
        .as_ref()
        .map_or_else(|| Digest::of(&[]), |s| s.revision);
    let mut archive = open(folder, layout, revision)?;
    let mut groups = sashiko_qa_core::Groups::new();
    archive.visit_stands(domain(), |stand, leaves| {
        let placements=leaves.iter().map(|&t|serde_json::json!({
            "object":object(t),"prototype":t.prototype,"root":t.root,"scale":t.scale,"yaw":t.yaw
        })).collect::<Vec<_>>();
        let entry = groups
            .entry(object(stand))
            .or_insert_with(|| placements.clone());
        if *entry != placements {
            return Err(io::Error::other("ambiguous forest stand"));
        }
        Ok(())
    })?;
    sashiko_qa_core::write_json(&out.join("groups.json"), &groups)?;
    Ok(())
}

#[cfg(feature = "review-cli")]
pub(crate) fn publish(assets: &Path, snapshot: &sashiko::asset::world::Snapshot) -> io::Result<()> {
    // Source-only reviews and collision fixtures have no render assets.
    if !assets.join("trees.json").try_exists()?
        || !assets.join("quiver-0-trunk.mesh").try_exists()?
    {
        return Ok(());
    }
    let directory = prototypes(assets)?;
    let layout = super::from_snapshot(snapshot, assets)?;
    let mut previous = fs::read_to_string(assets.join("world/current"))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .and_then(|r| Archive::open(&path(assets, r), r).ok());
    let cook = bake(&layout, snapshot.revision, &directory, previous.as_mut())?;
    let destination = path(assets, snapshot.revision);
    let check = Archive::from_bytes(cook.bytes.clone(), snapshot.revision)?;
    eprintln!(
        "forest {} trees, {} pages, {} rebuilt, {} reused",
        check.nodes()[check.root()].population,
        check.nodes().len(),
        cook.rebuilt,
        cook.reused
    );
    if previous.is_some_and(|a| a.revision() == snapshot.revision)
        && cook.rebuilt == 0
        && fs::read(&destination)? == cook.bytes
    {
        return Ok(());
    }
    sashiko_world_review_core::storage::atomic(&destination, &cook.bytes)
}
