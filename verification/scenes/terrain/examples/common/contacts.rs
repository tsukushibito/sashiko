use sashiko::math::Vec3;
use sashiko_world_cook::terrain::TerrainCook;
use std::{error::Error, fs::File, io::Write};

pub(super) fn check_walk(cook: &TerrainCook, log: &mut File) -> Result<(), Box<dyn Error>> {
    let terrain = cook.prepared()?;
    let map = cook.bedrock().ok_or("missing bedrock")?;
    let runtime = sashiko::landscape::TerrainRuntime::build(
        terrain.detail.clone(),
        &cook.document().scene,
        &cook.document().palette,
        terrain.pools.clone().ok_or("missing drainage")?,
        Some(map.clone()),
        cook.rocks().cloned(),
        None,
    )?;
    let grid = map.grid();
    let [w, h] = grid.dimensions();
    let mut protected = 0;
    for j in 0..h {
        for i in 0..w {
            let xz = grid.world([i, j]);
            let p = map.nearest(xz).ok_or("missing site")?;
            if (p.road > 0.18 || p.bank > 0.48) && i > 0 && j > 0 && i + 1 < w && j + 1 < h {
                let y = runtime.detail.height(xz).ok_or("missing terrain")?;
                if (runtime.feet(xz)?.y() - 0.02 - y).abs() > 0.005 {
                    return Err(format!("blocked road or river at {xz:?}").into());
                }
                protected += 1;
            }
        }
    }
    if protected == 0 {
        return Err("empty road and river sample".into());
    }
    let xz = [16.5, -40.];
    let bed = runtime.query(xz).ok_or("missing footpath")?.elevation;
    let lower = Vec3::new(xz[0], bed + 1.49, xz[1]);
    let bottom = runtime.feet_below(lower, 3.).ok_or("missing lower path")?;
    let top = runtime.feet(xz)?;
    let roof = runtime.ray(lower, Vec3::Y * 12.).ok_or("missing ceiling")?;
    let upper = top + Vec3::Y * 1.5;
    let up = runtime.camera_position(lower, upper, 0.12);
    let down = runtime.camera_position(upper, lower, 0.12);
    if (bottom.y() - bed).abs() > 0.03
        || roof.y() - bed < 1.9
        || top.y() - roof.y() < 1.
        || up.y() >= roof.y() - 0.1
        || down.y() <= top.y() + 0.09
    {
        return Err("shelf contact or camera clearance".into());
    }
    writeln!(
        log,
        "route,protected_sites,bed_m,ceiling_m,shelf_m,camera_m,start_m,end_m,travel_m"
    )?;
    for (route, start, camera) in [("lower", bottom, up), ("upper", top, down)] {
        let mut feet = start;
        for _ in 0..20 {
            feet = runtime.walk(feet, Vec3::Z * 0.04);
        }
        let travel = feet.z() - start.z();
        writeln!(
            log,
            "{route},{protected},{bed},{},{},{},{},{},{travel}",
            roof.y(),
            top.y(),
            camera.y(),
            start.y(),
            feet.y()
        )?;
        if travel < 0.6 || (feet.y() - start.y()).abs() > 0.65 {
            return Err(format!("blocked {route} path").into());
        }
    }
    Ok(())
}
