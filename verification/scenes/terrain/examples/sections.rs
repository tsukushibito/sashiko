//! Measure the *published* bed at half-metre intervals, including road microrelief.
//! These world-space transects stay fixed across recipe and topology changes.
use sashiko_world_cook::terrain::{TerrainCook, TerrainDocument};
use std::{error::Error, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let source = std::env::args_os().nth(1).map(PathBuf::from);
    let doc: TerrainDocument = match source {
        Some(path) => serde_json::from_slice(&std::fs::read(path)?)?,
        None => serde_json::from_slice(include_bytes!("../ravine.json"))?,
    };
    let cook = TerrainCook::new(doc)?;
    let bed = &cook.prepared()?.detail;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    writeln!(
        out,
        "section,x,z,base_m,detail_m,step_m,angle_deg,stone,soil_m,river_m"
    )?;
    for (name, [x, z], [dx, dz], cells) in [
        ("east", [5., -40.], [0.5, 0.], 84),
        ("west", [-8., -19.], [-0.5, 0.], 64),
        ("road", [-29., -95.], [0.5, 0.], 60),
        ("end", [-14., -110.], [0., 0.5], 50),
        ("ford", [-10., -3.5], [0.5, 0.], 40),
    ] {
        let mut prev = None;
        for i in 0..=cells {
            let [x, z] = [x + i as f32 * dx, z + i as f32 * dz];
            let p = bed.base().query([x, z]).ok_or("section outside grid")?;
            let h = bed.height([x, z]).ok_or("missing published bed")?;
            let step = h - prev.replace(h).unwrap_or(h);
            let angle = (step / 0.5).atan().to_degrees();
            writeln!(
                out,
                "{name},{x},{z},{},{h},{step},{angle},{},{},{}",
                p.elevation, p.material[0], p.soil_depth, p.river_depth
            )?;
        }
    }
    out.flush()?;
    Ok(())
}
