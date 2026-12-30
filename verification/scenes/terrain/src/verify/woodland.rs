//! CPU acceptance for the generated landscape, with or without the published sectors.
use super::*;
use sashiko::{
    asset::{Digest, terrain::plant_files},
    landscape::TerrainAtlas,
    terrain::TerrainSnapshot,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
mod valley;

#[derive(Default)]
struct SectorCheck {
    samples: usize,
    gravel: usize,
    max_gravel_shift: f32,
}

fn borders(ground: &Ground, atlas: &TerrainAtlas) -> Result<SectorCheck> {
    let layout = atlas.index().layout();
    let mut rocks = BTreeSet::new();
    let field = ground.rocks.as_ref().ok_or("missing field")?;
    let source = field
        .instances
        .iter()
        .map(|r| (r.id, r))
        .collect::<BTreeMap<_, _>>();
    let mut result = SectorCheck::default();
    for id in layout.grid().tiles() {
        let grid = layout.window(id, [1; 2])?;
        let page = atlas.read(id)?;
        let bed = TerrainSnapshot::from_tiles(grid, 1, vec![page.tile().clone()])?;
        for r in page.rocks() {
            if !rocks.insert(r.id) || r.owner != id {
                return Err("duplicate or misplaced outcrop".into());
            }
            let original = source.get(&r.id).ok_or("unregistered stone")?;
            let a = original.pose.center;
            let b = r.pose.center;
            let p = [a.x(), a.z()];
            if r.kind == sashiko::terrain::RockKind::Scree {
                let from = a.y() - ground.detail.height(p).ok_or("missing original path")?;
                let to = b.y() - bed.height(p).ok_or("missing delivered path")?;
                if [b.x(), b.z()] != p
                    || (from - to).abs() > 1e-4
                    || to.abs() > 0.48 * r.pose.size.y()
                {
                    return Err(format!("dislodged gravel at {p:?}, {from} => {to}").into());
                }
                result.gravel += 1;
                result.max_gravel_shift = result.max_gravel_shift.max((b.y() - a.y()).abs());
            } else if r.pose != original.pose {
                return Err("shifted rock in published sector".into());
            }
        }
        let end = grid.cells();
        for i in 0..=end {
            for point in [[i, 0], [i, end], [0, i], [end, i]] {
                let y = ground
                    .detail
                    .height(grid.world(point))
                    .ok_or("missing sector vertex")?;
                if (bed.vertex(point).elevation - y).abs() > 0.0001 {
                    return Err(format!("ground discontinuity at {id:?}, {point:?}").into());
                }
                result.samples += 1;
            }
        }
    }
    if result.gravel == 0
        || rocks.len() != field.instances.len()
        || field.instances.iter().any(|p| !rocks.contains(&p.id))
    {
        return Err("sector delivery lost an outcrop".into());
    }
    Ok(result)
}

fn walking(ground: &Ground) -> Result<f32> {
    let [x, z] = satoyama::OAK;
    let mut feet = ground.feet([x, z + 1.6])?;
    let start = feet + Vec3::Y * 1.2;
    let request = start - Vec3::Z * 3.;
    let camera = ground.camera_position(start, request, 0.1);
    if !(z + 0.18..z + 0.58).contains(&camera.z()) || ground.ray(start, request - start).is_some() {
        return Err(format!("trunk camera or terrain picking mismatch {camera:?}").into());
    }
    let mut distance = f32::INFINITY;
    for _ in 0..75 {
        feet = ground.walk(feet, -Vec3::Z * 0.04);
        distance = distance.min((feet.x() - x).hypot(feet.z() - z));
    }
    if !(0.39..0.62).contains(&distance) {
        return Err(format!("trunk clearance {distance}").into());
    }
    Ok(distance)
}

// Follow the whole centreline at walking speed, including the small
// stones and the boundaries at z=0. This uses the player's capsule.
fn footpath(ground: &Ground) -> Result<f32> {
    walk_path(ground, &satoyama::TRAIL)
}

fn walk_path(ground: &Ground, path: &[[f32; 2]]) -> Result<f32> {
    let mut feet = ground.feet(path[0])?;
    let mut worst = 0_f32;
    for line in path.windows(2) {
        let [x, z] = line[0];
        let [a, b] = line[1];
        let dx = a - x;
        let dz = b - z;
        let count = (dx.hypot(dz) / 0.04).ceil() as usize;
        for i in 1..=count {
            let t = i as f32 / count as f32;
            let target = Vec3::new(x + dx * t, feet.y(), z + dz * t);
            let step = target - feet;
            let previous = feet;
            feet = ground.walk(previous, step * (0.045 / step.length().max(0.045)));
            let err = (target.x() - feet.x()).hypot(target.z() - feet.z());
            if !err.is_finite() || err > 0.23 || (feet.y() - previous.y()).abs() > 0.21 {
                return Err(
                    format!("trail obstructed: {previous:?} to {target:?}, got {feet:?}").into(),
                );
            }
            worst = worst.max(err);
        }
    }
    Ok(worst)
}

pub(super) fn check(
    doc: Option<sashiko_world_cook::terrain::TerrainDocument>,
    sectors: Option<&Path>,
) -> Result<Value> {
    let doc = match doc {
        Some(d) => d,
        None => satoyama::document()?,
    };
    let scene = &doc.scene;
    let plants = scene.plants.len();
    let files = plant_files(scene);
    let mut forms = std::collections::BTreeMap::new();
    let mut counts = std::collections::BTreeMap::new();
    for p in &scene.plants {
        if let Some(bank) = scene.woodland.get(&p.asset) {
            *forms.entry(p.asset.clone()).or_insert(0usize) += 1;
            *counts.entry(bank.clone()).or_insert(0usize) += 1;
            if !files.contains(&format!("{}.tree", p.asset)) {
                return Err("missing planted model".into());
            }
        }
    }
    for key in ["konara", "arakashi", "sugi-ravine", "yamatsutsuji"] {
        for seed in 42..=44 {
            let name = format!("{key}-{seed}");
            if !forms.contains_key(&name)
                || scene.woodland.get(&name).map(String::as_str) != Some(key)
            {
                return Err(format!("missing habitat {name}").into());
            }
        }
        if counts.get(key).copied().unwrap_or(0) < 8 || !files.contains(&format!("{key}.foliage")) {
            return Err(format!("incomplete stand {key}").into());
        }
    }
    let grove = scene.grove.as_ref().ok_or("missing pine group")?;
    if !scene.plants.iter().any(|p| {
        p.asset == grove.asset && p.xz == [0., 0.] && (p.trunk * p.scale - 0.375).abs() < 0.001
    }) {
        return Err("missing 75 cm meadow pine".into());
    }
    let meadow = scene.meadow.as_ref().ok_or("missing grassland")?;
    for xz in satoyama::TRAIL {
        if !meadow.at(xz).excluded {
            return Err("grass across the worn trail".into());
        }
    }
    let bytes = serde_json::to_vec(&doc)?;
    let digest = Digest::of(&bytes);
    let copy = serde_json::from_slice(&bytes)?;
    let cook = TerrainCook::new(copy)?;
    if serde_json::to_vec(cook.document())? != bytes {
        return Err("source did not round-trip".into());
    }
    let mut ground = prepare(&cook)?;
    let p = satoyama::TRAIL[4];
    let compaction = |p| ground.detail.hit(p).map(|h| h.ground.compaction);
    let worn = compaction(p).ok_or("missing track")?;
    let verge = compaction([p[0] + 1.8, p[1]]).ok_or("missing verge")?;
    if worn < 0.58 || verge > 0.1 {
        return Err(format!("trail compaction {worn} / {verge}").into());
    }
    let rocks = ground
        .rocks
        .as_ref()
        .ok_or("missing outcrops")?
        .instances
        .len();
    if rocks < 20 {
        return Err("missing rock groups".into());
    }
    let clearance = walking(&ground)?;
    let mut deviation = footpath(&ground)?;
    let mut valley = if scene.blocks.is_empty() && scene.surround.is_none() {
        None
    } else {
        Some(valley::check(&cook, &mut ground)?)
    };
    let mut checked = SectorCheck::default();
    if let Some(path) = sectors {
        let atlas = TerrainAtlas::open(path)?;
        checked = borders(&ground, &atlas)?;
        ground = ground.with_sectors(atlas, digest)?;
        let _reader = ground.open_collision(satoyama::OAK)?;
        let nearby = walking(&ground)?;
        deviation = deviation.max(footpath(&ground)?);
        if (nearby - clearance).abs() > 0.025 {
            return Err("trunk shifted across sector boundary".into());
        }
        if let Some(data) = &mut valley {
            let _reader = ground.open_collision([66., 0.])?;
            data["sector_crossing_lateral_error_m"] = json!(valley::crossing(&ground)?);
            data["sector_hike"] = valley::hike(&cook, &mut ground, true)?;
        }
    }
    Ok(
        json!({"valley":valley,"plants":plants,"banks":counts,"forms":forms,"trail_lateral_error_m":deviation,"outcrops":rocks,"sector_edge_samples":checked.samples,"grounded_gravel":checked.gravel,"max_gravel_shift_m":checked.max_gravel_shift,
        "trunk_clearance_m":clearance,"compaction":[worn,verge],"document":digest.to_string()}),
    )
}
