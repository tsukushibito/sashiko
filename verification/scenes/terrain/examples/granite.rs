//! Shared material and shell acceptance stage. Uses normal terrain documents
//! and the same lighting, VSM and DDGI route as the ravine.
use sashiko::{
    math::Vec3,
    terrain::{RockKind, RockPose, TerrainSample},
};
use sashiko_world_cook::terrain::{
    TerrainCook, TerrainDocument, TerrainSource,
    granite::{PROTOTYPES, RockPin, RockRecipe},
};
use std::{error::Error, fs::File};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = args.next().ok_or("expected specimens.json [lod.csv]")?;
    let mut doc: TerrainDocument = serde_json::from_slice(include_bytes!("../ravine.json"))?;
    doc.recipe.source = TerrainSource::Uniform {
        sample: TerrainSample::soil(0.32),
    };
    doc.recipe.erosion.steps = 0;
    doc.layers.clear();
    doc.rivers
        .as_mut()
        .ok_or("missing runoff")?
        .min_catchment_m2 = None;
    let mut rocks = RockRecipe::default();
    for i in 0..PROTOTYPES {
        let row = i / 4;
        let size = Vec3::new(3.6, 2.65 + 0.62 * row as f32, 2.4);
        rocks.pins.push(RockPin {
            id: i as u64 + 1,
            kind: RockKind::Block,
            prototype: i as u16,
            pose: RockPose {
                center: Vec3::new(
                    (i % 4) as f32 * 4.1 - 6.15,
                    0.32 + 0.305 * size.y(),
                    -4.25 * row as f32,
                ),
                size,
                yaw: -0.19 + 0.13 * (i % 4) as f32,
                tilt: 0.04,
            },
        });
    }
    doc.bedrock.get_or_insert_default().rocks = Some(rocks);
    if let Some(path) = args.next() {
        use std::io::Write;
        let cook = TerrainCook::new(doc.clone())?;
        let rocks = cook.rocks().ok_or("missing specimens")?;
        let mut file = File::create(path)?;
        writeln!(
            file,
            "prototype,lod0,lod1,lod2,error1,error2,collision,indirect"
        )?;
        for (index, p) in rocks.library.prototypes.iter().enumerate() {
            let [a, b, c] = p.lods.each_ref().map(|m| m.triangles.len());
            writeln!(
                file,
                "{index},{a},{b},{c},{},{},{},{}",
                p.error[1],
                p.error[2],
                p.collision.triangles.len(),
                p.indirect.triangles.len()
            )?;
        }
    }
    serde_json::to_writer_pretty(File::create(output)?, &doc)?;
    Ok(())
}
