//! Write a portable offline viewer of the actual cook. No dependency on a GPU.
use sashiko::terrain::Geology;
use sashiko_world_cook::terrain::{TerrainCook, TerrainDocument};
use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = args.next().ok_or("expected output.html [source.json]")?;
    let mut doc: TerrainDocument = match args.next().map(PathBuf::from) {
        Some(path) => serde_json::from_slice(&std::fs::read(path)?)?,
        None => serde_json::from_slice(include_bytes!("../ravine.json"))?,
    };
    // Derive the field on an in-memory copy even when the input is a legacy recipe.
    doc.bedrock.get_or_insert_default();
    let cook = TerrainCook::new(doc)?;
    let map = cook.bedrock().ok_or("missing bedrock")?;
    let grid = map.grid();
    let [w, d] = grid.dimensions();
    let stride = (w - 1).max(d - 1).div_ceil(768);
    let [nx, nz] = [w, d].map(|n| (n - 1).div_ceil(stride) + 1);
    let mut file = BufWriter::new(File::create_new(output)?);
    let (head, tail) = include_str!("bedrock/atlas.html")
        .split_once("/*COOK*/")
        .unwrap();
    file.write_all(head.as_bytes())?;
    serde_json::to_writer(
        &mut file,
        &serde_json::json!({
            "origin":grid.world([0,0]), "step":grid.spacing()*stride as f32,
            "end":grid.world([w-1,d-1]), "nx":nx,"nz":nz, "tiles":grid.spec().tiles,
            "seed":cook.document().recipe.seed.to_string(),
        }),
    )?;
    write!(file, ";const sites=[")?;
    let mut rock = 0;
    let mut bank = 0;
    let mut cuts = 0;
    for j in 0..nz {
        for i in 0..nx {
            let point = [(i * stride).min(w - 1), (j * stride).min(d - 1)];
            let p = map
                .nearest(grid.world(point))
                .ok_or("invalid map coordinate")?;
            rock += usize::from(p.exposure >= 0.6);
            bank += usize::from(p.bank > 0.);
            cuts += usize::from(p.earthwork_m < -1.);
            let id = match p.geology {
                Geology::Granite => 0.,
                Geology::Sandstone => 1.,
                Geology::Alluvium => 2.,
            };
            for v in [
                p.exposure,
                p.weathering,
                p.eroded_m,
                p.deposited_m,
                p.earthwork_m,
                p.road,
                p.bank,
                p.wetness,
                p.catchment_m2,
                p.slope_rad.to_degrees(),
                p.curvature,
                p.joint_azimuth_rad.to_degrees(),
                p.joint_spacing_m,
                id,
                p.protection,
            ] {
                write!(file, "{v:.5},")?;
            }
        }
    }
    write!(file, "]")?;
    file.write_all(tail.as_bytes())?;
    file.flush()?;
    let report = cook.erosion();
    println!("{nx} x {nz}, exposure >= 0.6: {rock}, banks: {bank}, cut > 1 m: {cuts}");
    println!("Erosion report {report:?}");
    Ok(())
}
