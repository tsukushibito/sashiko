//! Exercise the same channel, crossing and homesteads as the player.
use super::*;
use sashiko_world_cook::terrain::TerrainEffect;
use satoyama::valley::{DECK, FARMS, VIEWS};

// On the long climbs the motor projects the requested step onto the
// slope. Check actual forward progress and cross-track error independently.
fn walk_lane(ground: &Ground, path: &[[f32; 2]]) -> Result<f32> {
    let mut feet = ground.feet(path[0])?;
    let mut worst = 0.0_f32;
    for line in path.windows(2) {
        let [x, z] = line[0];
        let [a, b] = line[1];
        let length = (a - x).hypot(b - z);
        if length < 0.001 {
            continue;
        }
        let mut budget = (length / 0.015).ceil() as usize + 5;
        loop {
            let to = Vec3::new(a - feet.x(), 0., b - feet.z());
            if to.length() < 0.04 {
                break;
            }
            if budget == 0 {
                return Err(format!("lane blocked at {feet:?} toward {a}, {b}").into());
            }
            budget -= 1;
            let next = ground.walk(feet, to.normalize_or_zero() * 0.046);
            let offset = ((a - x) * (next.z() - z) - (b - z) * (next.x() - x)).abs() / length;
            if !offset.is_finite() || offset > 0.23 || (next.y() - feet.y()).abs() > 0.21 {
                return Err(format!("left lane from {feet:?} to {next:?}").into());
            }
            worst = worst.max(offset);
            feet = next;
        }
    }
    Ok(worst)
}

pub(super) fn crossing(ground: &Ground) -> Result<f32> {
    let above = ground.feet([66., 0.])?;
    let rain = ground.structure_hit(above + Vec3::Y, -Vec3::Y * 2.);
    if (above.y() - DECK - 0.02).abs() > 0.003
        || !ground.sheltered(Vec3::new(66., -0.65, 0.))
        || rain.is_none_or(|hit| (hit.point.y() - DECK).abs() > 0.003)
    {
        return Err(format!("missing bridge deck or underside at {above:?}").into());
    }
    let path = [[49., 0.], [66., 0.], [83., 0.], [66., 0.], [49., 0.]];
    walk_path(ground, &path)
}

pub(super) fn check(cook: &TerrainCook, ground: &Ground) -> Result<Value> {
    let doc = cook.document();
    if doc.scene.cameras.len() != VIEWS + 1
        || doc.scene.blocks.is_empty()
        || satoyama::valley::views(&doc.scene).is_none()
    {
        return Err("incomplete valley landmarks".into());
    }
    for site in &doc.scene.cameras {
        let [x, y, z] = site.eye;
        if ground.detail.height([x, z]).is_none_or(|bed| bed >= y) {
            return Err(format!("valley station below terrain at {x}, {z}").into());
        }
    }
    let mut length = 0.;
    let mut min_depth = f32::INFINITY;
    let mut count = 0;
    let mut fall = 0.;
    let mut lanes = 0;
    let mut drift = 0.0_f32;
    for s in doc
        .layers
        .iter()
        .filter(|l| l.enabled)
        .flat_map(|l| &l.strokes)
    {
        if matches!(s.effect, TerrainEffect::Road { .. }) {
            drift = drift.max(walk_lane(ground, &s.area.polyline().collect::<Vec<_>>())?);
            lanes += 1;
        }
        let TerrainEffect::River { levels, .. } = &s.effect else {
            continue;
        };
        fall += levels[0] - levels[levels.len() - 1];
        let course = s.area.polyline().collect::<Vec<_>>();
        for pair in course.windows(2) {
            let [[x, z], [a, b]] = [pair[0], pair[1]];
            let (dx, dz) = (a - x, b - z);
            let n = dx.hypot(dz).ceil().max(1.) as usize;
            length += dx.hypot(dz);
            for j in 0..n {
                let t = (j as f32 + 0.5) / n as f32;
                let p = [x + dx * t, z + dz * t];
                let sample = cook.surface().query(p).ok_or("channel outside landscape")?;
                let hit = ground.detail.hit(p).ok_or("missing channel bed")?;
                let level = ground
                    .pools
                    .river()
                    .visible_height(hit, 0.)
                    .ok_or_else(|| format!("exposed river bed at {p:?}"))?;
                let depth = level - hit.ground.elevation;
                if depth < 0.1 || sample.flow[0] * dx + sample.flow[1] * dz <= 0. {
                    return Err(format!("broken channel at {p:?}, depth {depth}").into());
                }
                min_depth = min_depth.min(depth);
                count += 1;
            }
        }
    }
    if count == 0 || fall <= 0. || lanes != 4 {
        return Err("missing downhill channel or connecting lanes".into());
    }
    for &[x, z, y, _] in FARMS {
        if ground.feet([x, z])?.y() < y + 4. {
            return Err(format!("missing roof at {x} {z}").into());
        }
    }
    for p in &doc.scene.plants {
        if ground
            .detail
            .hit(p.xz)
            .is_some_and(|h| ground.pools.river().visible_height(h, 0.).is_some())
        {
            return Err(format!("tree in channel at {:?}", p.xz).into());
        }
    }
    let solids = doc.scene.blocks.len();
    let triangles = cook
        .surface()
        .grid()
        .tiles()
        .filter_map(|tile| ground.detail.tile(tile))
        .map(|t| t.triangles().len())
        .sum::<usize>();
    Ok(json!({
        "river_m":length,"fall_m":fall,"river_samples":count,"minimum_depth_m":min_depth,
        "blocks":solids,"houses":FARMS.len(),"terrain_triangles":triangles,
        "connecting_lanes": lanes, "max_lane_deviation_m": drift,
        "crossing_lateral_error_m":crossing(ground)?,
    }))
}
