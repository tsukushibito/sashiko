//! Paired ablations. These are shape measurements, not a learned realism score.
mod crossings;
mod sheet;

use crate::{Result, texture::Maps};
use sashiko_vegetation_cook::{
    Vec3,
    tree::{Bud, Design, Simulation, build_asset, grow},
};
use serde_json::json;
use std::{fs, path::Path, time::Instant};

const STAGES: [Simulation; 4] = [
    Simulation::Architecture,
    Simulation::Space,
    Simulation::Light,
    Simulation::Full,
];

pub fn run(mut d: Design, count: u32, maps: &Maps, out: &Path) -> Result<()> {
    fs::create_dir_all(out)?;
    let seed = d.growth.seed;
    let mut records = Vec::new();
    fs::write(out.join("preset.json"), serde_json::to_vec_pretty(&d)?)?;
    for i in 0..count {
        let mut views = Vec::new();
        for stage in STAGES {
            d.growth.seed = seed + u64::from(i);
            d.growth.simulation = stage;
            let start = Instant::now();
            let tree = grow(&d)?;
            let growth = start.elapsed().as_micros();
            let asset = build_asset(&tree)?;
            let total = start.elapsed().as_micros();
            let mut width = 0.0_f32;
            let mut length = 0.;
            let mut angle = 0.;
            let mut forks = 0;
            let mut center = Vec3::ZERO;
            let mut tips = 0;
            let mut terminal = vec![true; tree.segments().len()];
            let axes = tree.axes().collect::<Vec<_>>();
            for &(base, s) in &axes {
                let v = s.tip - base;
                length += v.length();
                if let Some(parent) = s.parent {
                    terminal[parent] = false;
                    let (p_base, p) = axes[parent];
                    if p.order != s.order {
                        let incident = (p.tip - p_base).normalize_or_zero();
                        angle += incident
                            .dot(v.normalize_or_zero())
                            .clamp(-1., 1.)
                            .acos()
                            .to_degrees();
                        forks += 1;
                    }
                }
            }
            for (s, end) in tree.segments().iter().zip(terminal) {
                if end && s.bud != Bud::Dead {
                    center += s.tip;
                    tips += 1;
                    width = width.max(s.tip.x().hypot(s.tip.z()));
                }
            }
            let bytes = asset
                .lods
                .iter()
                .flat_map(|l| [&l.wood, &l.foliage])
                .map(|m| {
                    std::mem::size_of_val(m.indices.as_slice())
                        + std::mem::size_of_val(m.vertices.as_slice())
                })
                .sum::<usize>();
            let n = tree.segments().len();
            records.push(json!({
                "seed":d.growth.seed,"stage":stage,"height_m":asset.height,"crown_radius_m":width,
                "live_tips":tips,"crown_center_m":center/tips.max(1) as f32,
                "mean_fork_degrees":angle/forks.max(1) as f32,
                "mean_segment_m":length/n as f32,"trunk_radius_m":tree.segments()[0].radius,
                "contacts":crossings::count(&axes),"segments":n,"mesh_bytes":bytes,
                "growth_us":growth,"total_us":total,
                "triangles":asset.lods.each_ref().map(|l|l.triangles())
            }));
            if i == 0 {
                views.push(asset);
            }
        }
        if i == 0 {
            let stages = views.iter().map(|a| &a.lods[0]).collect::<Vec<_>>();
            let levels = views.last().unwrap().lods.each_ref();
            let mut coverage = Vec::new();
            for (angle, file) in [(0., "front.png"), (1.2, "side.png")] {
                sheet::save(&out.join(file), &stages, maps, angle)?;
                coverage.push(sheet::save(
                    &out.join(format!("lod-{file}")),
                    &levels,
                    maps,
                    angle,
                )?);
            }
            fs::write(
                out.join("coverage.json"),
                serde_json::to_vec_pretty(&coverage)?,
            )?;
        }
    }
    fs::write(
        out.join("metrics.json"),
        serde_json::to_vec_pretty(&records)?,
    )?;
    println!("{} paired tree samples in {}", records.len(), out.display());
    Ok(())
}
