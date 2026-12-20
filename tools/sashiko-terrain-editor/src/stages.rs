//! Each stage reads only immutable declared dependencies. Runtime tile and
//! water codecs are reused, so the cached calculation cannot bypass loading checks.
use crate::Result;
use sashiko::{
    asset::terrain::{decode, encode},
    terrain::{HydrologyMap, PoolNetwork, TerrainDetail, TerrainSnapshot},
};
use sashiko_world_cook::{
    terrain::{FACE_BUDGET, PreparedTerrain, TerrainDocument},
    terrain_pages::TerrainBuild,
};
use std::{fs, path::Path, sync::Arc};

pub fn run(doc: &TerrainDocument, step: &str, out: &Path, deps: &Path) -> Result<()> {
    doc.validate()?;
    let grid = doc.recipe.grid;
    let dest = out.join(step);
    fs::create_dir_all(&dest)?;
    let write = |surface: &TerrainSnapshot| -> Result<()> {
        for (i, tile) in surface.tiles().iter().enumerate() {
            fs::write(dest.join(i.to_string()), encode(tile))?;
        }
        Ok(())
    };
    let load = |name: &str| -> Result<_> {
        let tiles = (0..grid.tile_count())
            .map(|i| decode(grid, &fs::read(deps.join(name).join(i.to_string()))?))
            .collect::<std::io::Result<_>>()?;
        Ok(TerrainSnapshot::from_tiles(grid, 1, tiles)?)
    };
    let map = || -> Result<Arc<HydrologyMap>> {
        Ok(Arc::new(serde_json::from_slice(&fs::read(
            deps.join("channels/water"),
        )?)?))
    };
    let detail = || -> Result<TerrainDetail> {
        Ok(TerrainDetail::decode(
            load("channels")?,
            FACE_BUDGET,
            |i| fs::read(deps.join("detail").join(i.to_string())),
        )?)
    };
    match step {
        "base" => write(&doc.recipe.generate()?)?,
        "layers" => write(&doc.compose(&load("base")?)?)?,
        "channels" => {
            let (surface, drainage) = doc.channels(&load("layers")?)?;
            write(&surface)?;
            fs::write(
                dest.join("water"),
                serde_json::to_vec(drainage.as_deref().ok_or("project requires drainage")?)?,
            )?;
        }
        "detail" => {
            let d = doc.refine(&load("channels")?, Some(map()?.as_ref()), FACE_BUDGET)?;
            for (i, id) in grid.tiles().enumerate() {
                fs::write(dest.join(i.to_string()), d.tile(id).unwrap().encode())?;
            }
        }
        "pools" => fs::write(dest.join("network"), detail()?.drainage(map()?)?.encode())?,
        "placement" => {
            let surface = detail()?;
            for p in &doc.scene.plants {
                surface
                    .height(p.xz)
                    .ok_or("plant outside detailed ground")?;
            }
            fs::write(
                dest.join("layout.json"),
                serde_json::to_vec(&doc.scene.plants)?,
            )?;
        }
        "terrain" => {
            if serde_json::to_vec(&doc.scene.plants)?
                != fs::read(deps.join("placement/layout.json"))?
            {
                return Err("inconsistent vegetation placement".into());
            }
            let d = detail()?;
            let pools = PoolNetwork::decode(&d, map()?, &fs::read(deps.join("pools/network"))?)?;
            let data = PreparedTerrain {
                detail: d,
                pools: Some(Arc::new(pools)),
            };
            let mut build = TerrainBuild::from_parts(doc, data.detail.base(), &data, None)?;
            build.attach(&deps.join("ground"))?;
            build.vegetation(&deps.join("plants"))?;
            sashiko_world_review_core::terrain_store::publish(&dest, &build, None)?;
            fs::remove_file(dest.join("terrain.lock"))?;
        }
        _ => return Err("unknown terrain stage".into()),
    }
    Ok(())
}
