//! Apply the graded profile to a copy of a source and compare authored
//! channel levels, tread heights, cut volume and fill over the shared lattice.
use sashiko_world_cook::terrain::{TerrainCook, TerrainDocument, TerrainEffect};
use std::{error::Error, fs::File, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let out = PathBuf::from(args.next().ok_or("expected output directory [source]")?);
    let mut doc: TerrainDocument = match args.next() {
        Some(file) => serde_json::from_reader(File::open(file)?)?,
        None => serde_json::from_slice(include_bytes!("../ravine.json"))?,
    };
    doc.bedrock.get_or_insert_default();
    let original = TerrainCook::new(doc.clone())?;
    for layer in &mut doc.layers {
        for stroke in &mut layer.strokes {
            if let TerrainEffect::Road { grading, .. } = &mut stroke.effect {
                // Keep the precisely painted overlap of the path and ford.
                grading.get_or_insert_default().authored_crossings = true;
            }
        }
    }
    compare(&original, &doc, &out, "grading")?;
    serde_json::to_writer_pretty(File::create(out.join("graded.json"))?, &doc)?;
    doc.bedrock.get_or_insert_default().exfoliation_m = 0.72;
    compare(&original, &doc, &out, "relief")?;
    serde_json::to_writer_pretty(File::create(out.join("rocky.json"))?, &doc)?;
    Ok(())
}

fn compare(
    original: &TerrainCook,
    doc: &TerrainDocument,
    out: &std::path::Path,
    name: &str,
) -> Result<(), Box<dyn Error>> {
    let update = original.update(doc.clone())?;
    let new = &update.cooked;
    // A layer-painted river is part of the authored scene. Tributaries
    // carved later from the catchment react to the changed watershed.
    let painted = original.document().compose(original.source())?;
    let revised = doc.compose(new.source())?;
    let strata = original.bedrock().ok_or("no original terrain data")?;
    let grid = strata.grid();
    let [w, h] = grid.dimensions();
    let mut moved = 0;
    let mut wet = 0;
    let mut tread = 0;
    let mut water_delta = 0;
    let mut authored = 0;
    let mut river_changes = 0;
    let mut shoulder_changes = 0;
    let mut shoulder_peak = 0_f32;
    let mut water_peak = 0_f32;
    let mut level_peak = 0_f32;
    let mut flow_peak = 0_f32;
    let mut wet_flip = 0;
    let mut altered_tread = 0;
    let mut cuts = 0.;
    let mut fills = 0.;
    let mut peak = 0f32;
    let mut at = [0.; 2];
    for j in 0..h {
        for i in 0..w {
            let p = [i, j];
            let xz = grid.world(p);
            let site = strata.nearest(xz).ok_or("missing site")?;
            let a = original.surface().vertex(p);
            let b = new.surface().vertex(p);
            if site.road == 1. {
                tread += 1;
                if a.elevation != b.elevation {
                    if altered_tread < 3 {
                        eprintln!("tread {xz:?}, {} -> {}", a.elevation, b.elevation);
                    }
                    altered_tread += 1;
                }
            } else if site.road > 0.9999 {
                let gap = (a.elevation - b.elevation).abs();
                shoulder_changes += usize::from(gap > 0.00001);
                shoulder_peak = shoulder_peak.max(gap);
            }
            let channel = painted.vertex(p).river_depth > 0. || revised.vertex(p).river_depth > 0.;
            authored += usize::from(channel);
            if a.river_depth > 0. || b.river_depth > 0. {
                wet += 1;
                if a.river_depth != b.river_depth || a.elevation != b.elevation || a.flow != b.flow
                {
                    if channel && river_changes < 4 {
                        eprintln!(
                            "channel {xz:?}, bed {} -> {}, depth {} -> {}",
                            a.elevation, b.elevation, a.river_depth, b.river_depth
                        );
                    }
                    water_delta += 1;
                    river_changes += usize::from(channel);
                    wet_flip += usize::from((a.river_depth > 0.) != (b.river_depth > 0.));
                    water_peak = water_peak.max((a.river_depth - b.river_depth).abs());
                    level_peak = level_peak
                        .max(((a.elevation + a.river_depth) - (b.elevation + b.river_depth)).abs());
                    flow_peak = flow_peak.max((a.flow[0] - b.flow[0]).hypot(a.flow[1] - b.flow[1]));
                }
            }
            let delta = b.elevation - a.elevation;
            moved += usize::from(delta.abs() > 0.001);
            let area = f64::from(grid.spacing()).powi(2)
                * if i == 0 || i + 1 == w { 0.5 } else { 1. }
                * if j == 0 || j + 1 == h { 0.5 } else { 1. };
            cuts += area * f64::from((-delta).max(0.));
            fills += area * f64::from(delta.max(0.));
            if delta.abs() > peak {
                peak = delta.abs();
                at = xz;
            }
        }
    }
    let summary = serde_json::json!({
        "moved_over_mm":moved,"wet":wet,"water_changes":water_delta,
        "authored":authored,"river_changes":river_changes,
        "wet_flip":wet_flip,"max_depth_delta_m":water_peak,"max_flow_delta_m_s":flow_peak,"max_level_delta_m":level_peak,
        "shoulder_changes":shoulder_changes,"shoulder_peak_m":shoulder_peak,
        "tread":tread,"tread_changes":altered_tread,"peak_m":peak,"at":at,
        "extra_cut_m3":cuts,"extra_fill_m3":fills,
        "collision_tiles":update.changes.collision.len(),
        "strata_tiles":update.changes.bedrock.len(),"erosion":new.erosion(),
    });
    println!("{summary}");
    serde_json::to_writer_pretty(File::create(out.join(format!("{name}.json")))?, &summary)?;
    if river_changes > 0 || altered_tread > 0 || tread == 0 || authored == 0 || moved == 0 {
        return Err("check graded cross-sections and protected route".into());
    }
    Ok(())
}
