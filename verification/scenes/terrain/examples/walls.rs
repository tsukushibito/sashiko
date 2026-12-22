//! A small art-directed reach of the current valley. Emit ordinary editable
//! documents with independent switches for rock geometry and mineral shading.
use sashiko::{
    math::Vec3,
    terrain::{RockKind, RockPose},
};
use sashiko_world_cook::terrain::{
    TerrainCook, TerrainDocument,
    granite::{RockPin, RockRecipe, RockSupport},
};
use std::{error::Error, fs::File, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let out = PathBuf::from(args.next().ok_or("expected output directory [source]")?);
    let mut doc: TerrainDocument = match args.next() {
        Some(source) => serde_json::from_reader(File::open(source)?)?,
        None => serde_json::from_slice(include_bytes!("../ravine.json"))?,
    };
    doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe::default());
    let cook = TerrainCook::new(doc.clone())?;
    let strata = cook.bedrock().ok_or("missing bedrock")?;
    let field = cook.rocks().ok_or("missing granite")?;
    let bed = cook.surface();
    let mut report = File::create(out.join("support.csv"))?;
    writeln!(report, "id,embedded,exposed,blocked,min_m,max_m,ok")?;
    let mut pins = Vec::new();
    let mut rejected = 0;
    // The offsets are relative to the bed at the centre of each block.
    // All views use the same world axes, ground and channel levels.
    for (id, prototype, x, z, lift, size, yaw, tilt) in [
        // The eastern shelf projects above a walkable lower terrace.
        (101, 0, 20., -40., 2.7, [11.4, 5.1, 13.5], -1.54, 0.025),
        (102, 4, 24.8, -40.6, 0.42, [13.3, 11.8, 8.4], -1.47, -0.085),
        (103, 6, 27.4, -42.3, 1.1, [9.8, 6.3, 7.8], -1.52, -0.03),
        (104, 7, 23.3, -32.6, 0.55, [7.5, 11.2, 7.8], -1.29, -0.17),
        (105, 1, 20.4, -33.6, 0.8, [4.1, 7.3, 5.8], -1.61, -0.15),
        (106, 9, 20., -47., 1.25, [5.5, 8.4, 6.6], -1.8, 0.08),
        (107, 5, 17.3, -47.5, 0.33, [6.2, 4.2, 6.1], -1.57, 0.08),
        (108, 10, 16.1, -34.1, 0.38, [3.8, 2.6, 3.4], -1.09, 0.21),
        (109, 7, 13.7, -34.6, 0.33, [1.5, 1.2, 1.75], -1.68, -0.3),
        (110, 3, 15.3, -31.9, 0.22, [2.1, 1.11, 1.6], -1.27, 0.31),
        (111, 10, 18.2, -44.3, 1.3, [3.6, 8.1, 5.6], -1.25, -0.21),
        (112, 2, 17.2, -35.8, 1.17, [2.8, 7.8, 3.7], -1.61, 0.2),
        (113, 1, 18.8, -44.8, 4.84, [5.6, 10., 4.8], -1.52, -0.17),
        (114, 3, 19.5, -31.7, 0.58, [5.2, 4.9, 4.4], -1.26, 0.17),
        (115, 11, 15.5, -44.5, 0.79, [4.7, 3.4, 4.1], -1.42, 0.21),
        (116, 9, 13.7, -43.9, 0.4, [1.87, 1.4, 2.1], -1.08, -0.28),
        (117, 6, 13.3, -42., 0.25, [1.63, 0.97, 1.75], -1.41, 0.14),
        (118, 7, 13.6, -37.4, 0.49, [2.3, 2.85, 2.1], -1.06, 0.22),
        (119, 3, 14.5, -36.9, 0.24, [2., 1.68, 1.5], -1.33, 0.16),
        // Western foreground, including detached blocks and decorative gravel.
        (201, 1, -21.9, -20.8, -0.85, [9., 9.2, 6.2], 1.39, 0.12),
        (202, 10, -19.4, -19.7, -0.48, [8., 7.6, 5.5], 1.18, -0.22),
        (203, 6, -17.3, -16.3, 0.19, [4.1, 3.7, 3.6], 1.39, 0.14),
        (204, 11, -18.8, -23.6, 0.22, [6., 6.8, 4.2], 1.14, -0.13),
        (205, 2, -15.5, -18.95, 0.35, [2.36, 2.3, 2.7], 1.06, 0.28),
        (206, 6, -14.6, -17.8, 0.23, [1.36, 1., 1.5], 1.41, -0.24),
        (207, 11, -13.1, -19.4, 0.21, [1.07, 0.98, 1.4], 0.54, 0.43),
        (208, 7, -14.6, -16.1, 0.12, [0.64, 0.51, 0.77], 2.12, -0.35),
        (209, 3, -13.8, -16.8, 0.04, [0.32, 0.26, 0.25], 1.14, -0.22),
        (210, 10, -14.1, -16.6, 0.02, [0.23, 0.14, 0.16], 1.84, 0.18),
        (211, 9, -16.4, -18.95, 0.61, [2.7, 4.6, 3.1], 1.06, -0.17),
        (212, 8, -18., -14.3, 1.0, [3.2, 5.3, 4.3], 1.44, 0.18),
        (213, 1, -14.8, -21.6, 0.31, [2.1, 2.6, 2.9], 1.64, 0.22),
        // The finishing cut keeps the carriageway and the termination open.
        (301, 1, -18.1, -94., -3.2, [6., 13., 4.4], 1.52, 0.02),
        (302, 5, -17.4, -89.6, -0.83, [5.3, 7.2, 3.3], 1.52, 0.09),
        (303, 9, -14., -99., -1.73, [6.7, 8.6, 3.7], 0.04, -0.06),
        (304, 2, -17.3, -86.2, 0.4, [2.3, 3.1, 2.9], 1.42, -0.13),
    ] {
        let y = bed.height([x, z]).ok_or("outside pilot region")?;
        let pose = RockPose {
            center: Vec3::new(x, y + lift, z),
            size: size.into(),
            yaw,
            tilt,
        };
        let kind = if pose.size.y() < 0.6 {
            RockKind::Scree
        } else if pose.size.y() < 3. {
            RockKind::Block
        } else {
            RockKind::Wall
        };
        let shape = &field.library.prototypes[prototype as usize].collision;
        let s = RockSupport::inspect(bed, strata, shape, pose);
        writeln!(
            report,
            "{id},{},{},{},{:.3},{:.3},{}",
            s.embedded,
            s.exposed,
            s.blocked,
            s.min_m,
            s.max_m,
            s.grounded()
        )?;
        if !s.grounded() {
            eprintln!("placement {id} at {x},{y},{z}: {s:?}");
            rejected += 1;
        }
        pins.push(RockPin {
            id,
            prototype,
            pose,
            kind,
        });
    }
    if rejected != 0 {
        return Err("check pilot supports and protected routes".into());
    }
    for (name, shape, mineral_surface) in [
        ("material", false, true),
        ("shape", true, false),
        ("walls", true, true),
    ] {
        doc.bedrock.get_or_insert_default().rocks = Some(RockRecipe {
            pins: if shape { pins.clone() } else { vec![] },
            mineral_surface,
        });
        serde_json::to_writer_pretty(File::create(out.join(format!("{name}.json")))?, &doc)?;
    }
    check_walk(
        &cook.update(doc)?.cooked,
        &mut File::create(out.join("contact.csv"))?,
    )?;
    Ok(())
}

fn check_walk(cook: &TerrainCook, log: &mut File) -> Result<(), Box<dyn Error>> {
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
