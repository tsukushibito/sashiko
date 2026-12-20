use super::Result;
#[cfg(all(windows, feature = "native", test))]
pub use sashiko::landscape::Habitat;
pub use sashiko::landscape::TerrainRuntime as Ground;
use sashiko::terrain::TerrainChangeSet;
#[cfg(all(windows, feature = "native"))]
pub use sashiko_world_cook::terrain::FACE_BUDGET;
use sashiko_world_cook::terrain::TerrainCook;

pub fn prepare(cook: &TerrainCook) -> Result<Ground> {
    let bed = cook.prepared()?;
    Ground::build(
        bed.detail.clone(),
        &cook.document().palette,
        bed.pools.clone().ok_or("missing drainage")?,
        None,
    )
}
pub fn rebuild(old: &Ground, cook: &TerrainCook) -> Result<(Ground, TerrainChangeSet)> {
    let bed = cook.prepared()?;
    let delta = bed.detail.changes_from(&old.detail);
    Ok((
        Ground::build(
            bed.detail.clone(),
            &cook.document().palette,
            bed.pools.clone().ok_or("missing drainage")?,
            Some((old, &delta)),
        )?,
        delta,
    ))
}
