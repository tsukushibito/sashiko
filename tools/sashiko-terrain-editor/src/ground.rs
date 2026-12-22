use super::Result;
pub use sashiko::landscape::TerrainRuntime as Ground;
use sashiko::terrain::TerrainChangeSet;
use sashiko_world_cook::terrain::TerrainCook;

pub fn prepare(cook: &TerrainCook) -> Result<Ground> {
    let bed = cook.prepared()?;
    Ground::build(
        bed.detail.clone(),
        &cook.document().scene,
        &cook.document().palette,
        bed.pools.clone().ok_or("missing drainage")?,
        cook.bedrock().cloned(),
        cook.rocks().cloned(),
        None,
    )
}
pub fn rebuild(old: &Ground, cook: &TerrainCook) -> Result<(Ground, TerrainChangeSet)> {
    let bed = cook.prepared()?;
    let delta = old.changes_to(&bed.detail, cook.bedrock(), cook.rocks().map(AsRef::as_ref));
    Ok((
        Ground::build(
            bed.detail.clone(),
            &cook.document().scene,
            &cook.document().palette,
            bed.pools.clone().ok_or("missing drainage")?,
            cook.bedrock().cloned(),
            cook.rocks().cloned(),
            Some((old, &delta)),
        )?,
        delta,
    ))
}
