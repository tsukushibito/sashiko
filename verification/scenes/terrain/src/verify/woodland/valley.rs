//! Exercise the same channel, crossing and homesteads as the player.
use super::*;
use sashiko::landscape::CollisionStream;
use sashiko::terrain::{GrassPaint, GrassStroke, RockMesh, RockPose};
use sashiko_world_cook::terrain::TerrainEffect;
use satoyama::valley::{DECK, FARMS, VIEWS, climb};

mod decks;

// On the long climbs the motor projects the requested step onto the
// slope. Check actual forward progress and cross-track error independently.
fn walk_lane(
    ground: &mut Ground,
    path: &[[f32; 2]],
    mut stream: Option<&mut CollisionStream>,
) -> Result<f32> {
    let mut feet = ground.feet(path[0])?;
    let mut worst = 0.0_f32;
    for line in path.windows(2) {
        let [x, z] = line[0];
        let [a, b] = line[1];
        if let Some(reader) = stream.as_deref_mut() {
            // This is a passage check, independent of disk or walking speed.
            // Wait for each new collision neighbourhood at the tile edge.
            let start = Instant::now();
            loop {
                reader.advance(ground, [x, z])?;
                let stats = reader.stats();
                if stats.reads.failed != 0 || start.elapsed().as_secs() > 10 {
                    return Err(format!("collision stream stalled near {x}, {z}: {stats:?}").into());
                }
                if stats.complete {
                    break;
                }
                std::thread::yield_now();
            }
        }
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

// Independent of the renderer. Keep the moving lens and its near plane
// above the actual free surface and clear of the oriented rock envelopes.
fn stream_passage(ground: &Ground) -> Result<Value> {
    let area = ground.scene.stream.ok_or("missing stream extent")?;
    let field = ground.rocks.as_ref().ok_or("missing channel rocks")?;
    let mut min_water = f32::INFINITY;
    let mut min_rock = f32::INFINITY;
    let mut slow = f32::INFINITY;
    let mut fast = 0.0_f32;
    let samples = satoyama::valley::STREAM_STEPS + 1;
    for tick in 1..=samples {
        let (eye, focus) = satoyama::valley::stream_run(tick);
        let xz = [eye.x(), eye.z()];
        let water = ground
            .detail
            .hit(xz)
            .and_then(|h| ground.pools.river().visible_height(h, 0.))
            .ok_or_else(|| format!("camera lost stream at frame {tick}"))?;
        if (focus - eye).length() < 0.5 || area.margin(xz) < 0. {
            return Err(format!("bad stream camera at frame {tick}").into());
        }
        min_water = min_water.min(eye.y() - water);
        let [u, v] = ground.detail.base().flow_at(xz).ok_or("missing flow")?;
        slow = slow.min(u.hypot(v));
        fast = fast.max(u.hypot(v));
        for rock in &field.instances {
            let p = rock.pose;
            let d = eye - p.center;
            if d.length() > p.size.length() + 2. {
                continue;
            }
            let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| d.dot(p.rotate(v)).abs());
            let gap = Vec3::new(
                (x - 0.5 * p.size.x()).max(0.),
                (y - 0.5 * p.size.y()).max(0.),
                (z - 0.5 * p.size.z()).max(0.),
            );
            min_rock = min_rock.min(gap.length());
        }
    }
    if min_water < 0.28 || min_rock < 0.21 || slow > 0.85 || fast < 1.6 {
        return Err(format!(
            "invalid passage: water {min_water}, rock {min_rock}, current {slow}..{fast}"
        )
        .into());
    }
    Ok(
        json!({"samples":samples,"water_clearance_m":min_water,"rock_clearance_m":min_rock,"current_mps":[slow,fast]}),
    )
}

pub(super) fn hike(cook: &TerrainCook, ground: &mut Ground, sectors: bool) -> Result<Value> {
    let mut route = climb::route(cook.document());
    if route.first() != Some(&[175., -23.]) || route.last() != Some(&climb::LOOKOUT) {
        return Err("missing route from the logging road to the saddle".into());
    }
    let meadow = ground.scene.meadow.as_ref().ok_or("missing grassland")?;
    if let Some(p) = route.iter().find(|&&p| !meadow.at(p).excluded) {
        return Err(format!("grass across the hiking trail at {p:?}").into());
    }
    let mut stream = sectors
        .then(|| ground.open_collision(route[0]))
        .transpose()?;
    let [x, y, z] = climb::CROSSING;
    let deck = ground.feet([x, z])?;
    let water = ground.contact([x, z], &[]).ok_or("missing crossing")?;
    if (deck.y() - y - 0.02).abs() > 0.003 || water.1 <= 0. || water.0 + 0.6 >= y {
        return Err(format!("invalid crossing at {deck:?}, water {water:?}").into());
    }
    let length: f32 = route
        .windows(2)
        .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
        .sum();
    let start = ground.feet(route[0])?;
    let ascent = walk_lane(ground, &route, stream.as_mut())?;
    let lookout = ground.feet(climb::LOOKOUT)?;
    let gain = lookout.y() - start.y();
    if gain < 40. {
        return Err("mountain route does not reach the high saddle".into());
    }
    route.reverse();
    let descent = walk_lane(ground, &route, stream.as_mut())?;
    Ok(
        json!({"length_m":length,"rise_m":gain,"ascent_error_m":ascent,"descent_error_m":descent,"deck_above_water_m":y-water.0}),
    )
}

// A wet centre line alone missed a perched channel on the outside of
// the steep bends. Check both banks at the outer edge of the cut, up
// to the common floodplain where the main river takes over.
fn bank_height(
    ground: &Ground,
    point: [f32; 2],
    tangent: [f32; 2],
    width: f32,
    water: f32,
) -> Result<f32> {
    let [x, z] = point;
    let [u, v] = tangent;
    let scale = width / u.hypot(v);
    let mut lowest = f32::INFINITY;
    for k in [-scale, scale] {
        let p = [x - k * v, z + k * u];
        let height = ground.detail.height(p).ok_or("missing tributary bank")? - water;
        if height < 0.1 {
            return Err(format!("low tributary bank at {p:?}: {height} m above water").into());
        }
        lowest = lowest.min(height);
    }
    Ok(lowest)
}

// The painted spline follows each entire dry bed. The short, straight
// strokes only mark the toe of the fan. A small lip of debris can hold
// water locally, but a spur blocking a whole reach should fail inspection.
fn gullies(cook: &TerrainCook, ground: &Ground) -> Result<Value> {
    let mut count = 0;
    let mut max_rise = 0.0_f32;
    let mut min_fall = f32::INFINITY;
    for s in cook
        .document()
        .layers
        .iter()
        .filter(|l| l.enabled && l.id == satoyama::valley::GULLY_LAYER)
        .flat_map(|l| &l.strokes)
        .filter(|s| s.area.spline && matches!(s.effect, TerrainEffect::Paint { .. }))
    {
        let mut course = s.area.polyline();
        let head = course.next().ok_or("empty dry channel")?;
        let top = ground.detail.height(head).ok_or("missing gully head")?;
        let mut low = top;
        let mut last = top;
        for p in course {
            last = ground.detail.height(p).ok_or("gully outside terrain")?;
            low = low.min(last);
            max_rise = max_rise.max(last - low);
            if max_rise > 1.5 {
                return Err(format!("dry channel obstructed by {max_rise} m at {p:?}").into());
            }
        }
        min_fall = min_fall.min(top - last);
        count += 1;
    }
    if count != 12 || min_fall <= 0. {
        return Err("missing or reversed dry channel".into());
    }
    Ok(json!({"count":count,"min_fall_m":min_fall,"max_rise_m":max_rise}))
}

struct Channels {
    length: f32,
    fall: f32,
    min_depth: f32,
    count: usize,
    tributaries: Vec<Value>,
}

fn channels(cook: &TerrainCook, ground: &Ground) -> Result<Channels> {
    let mut length = 0.;
    let mut min_depth = f32::INFINITY;
    let mut count = 0;
    let mut tributaries = Vec::new();
    let mut mouths = BTreeSet::new();
    let strokes = cook
        .document()
        .layers
        .iter()
        .filter(|l| l.enabled)
        .flat_map(|l| &l.strokes);
    let [x, z, _] = satoyama::valley::CHANNEL[0];
    let (main, main_levels) = strokes
        .clone()
        .find_map(|s| match &s.effect {
            TerrainEffect::River { levels, .. } if s.area.points.first() == Some(&[x, z]) => {
                Some((&s.area, levels))
            }
            _ => None,
        })
        .ok_or("missing trunk river")?;
    let mut overlap = GrassStroke {
        path: main.polyline().collect(),
        radius: main.radius,
        paint: GrassPaint::Exclude(true),
    };
    let mut fall = 0.;
    for s in strokes {
        let TerrainEffect::River { levels, .. } = &s.effect else {
            continue;
        };
        let branch = s.area.points.first() != main.points.first();
        overlap.radius = main.radius + s.area.radius;
        let drop = levels[0] - levels[levels.len() - 1];
        let [mx, mz] = *s.area.points.last().ok_or("missing river mouth")?;
        if branch {
            let knot = main
                .points
                .iter()
                .zip(main_levels)
                .position(|(p, h)| *p == [mx, mz] && Some(h) == levels.last())
                .ok_or_else(|| format!("disconnected tributary at {mx}, {mz}"))?;
            if !mouths.insert(knot) {
                return Err(format!("duplicate tributary at {mx}, {mz}").into());
            }
        }
        let mut bank = f32::INFINITY;
        let mut sections = 0;
        let mut distance = 0.;
        let mut previous = f32::INFINITY;
        let mut uphill = 0.0_f32;
        let course = s.area.polyline().collect::<Vec<_>>();
        for pair in course.windows(2) {
            let [[x, z], [a, b]] = [pair[0], pair[1]];
            let (dx, dz) = (a - x, b - z);
            let n = dx.hypot(dz).ceil().max(1.) as usize;
            distance += dx.hypot(dz);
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
                if branch && !overlap.touches(p) {
                    bank = bank.min(bank_height(ground, p, [dx, dz], s.area.radius, level)?);
                    uphill = uphill.max(level - previous);
                    if uphill > 0.001 {
                        return Err(
                            format!("tributary runs uphill by {uphill} m near {p:?}").into()
                        );
                    }
                    previous = level;
                    sections += 1;
                }
                count += 1;
            }
        }
        length += distance;
        if branch {
            if drop <= 0. || sections == 0 {
                return Err("missing tributary reach".into());
            }
            tributaries.push(json!({"mouth":[mx,mz],"length_m":distance,"fall_m":drop,
                "sections":sections,"lowest_bank_m":bank,"uphill_m":uphill}));
        } else {
            fall = drop;
        }
    }
    if count == 0 || fall <= 0. || tributaries.len() != 2 {
        return Err("missing downhill channel".into());
    }
    Ok(Channels {
        length,
        fall,
        min_depth,
        count,
        tributaries,
    })
}

// A centre embedded in a cut is not enough. On a steep bank a simplified
// mesh can lose the toe below the surface, or disappear into the hillside.
fn crosses_bed(mesh: &RockMesh, pose: RockPose, height: impl Fn([f32; 2]) -> Option<f32>) -> bool {
    let (mut below, mut above) = (false, false);
    for &index in mesh.triangles.iter().flatten() {
        let p = pose.point(mesh.positions[index as usize]);
        if let Some(y) = height([p.x(), p.z()]) {
            below |= p.y() < y;
            above |= p.y() > y;
            if below && above {
                return true;
            }
        }
    }
    false
}

fn grounded_rock_lods(ground: &Ground) -> Result<usize> {
    let rocks = ground.rocks.as_ref().ok_or("missing valley outcrops")?;
    let mut checked = 0;
    for rock in &rocks.instances {
        let prototype = &rocks.library.prototypes[rock.prototype as usize];
        for (lod, mesh) in prototype.lods.iter().enumerate() {
            if !crosses_bed(mesh, rock.pose, |xz| ground.detail.height(xz)) {
                return Err(format!(
                    "rock {} LOD {lod} does not cross the bed at {:?}",
                    rock.id, rock.pose.center
                )
                .into());
            }
            checked += 1;
        }
    }
    Ok(checked)
}

pub(super) fn check(cook: &TerrainCook, ground: &mut Ground) -> Result<Value> {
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
    let mut lanes = 0;
    let mut drift = 0.0_f32;
    // The two narrower cuts are checked together via the footbridge.
    for s in doc
        .layers
        .iter()
        .filter(|l| l.enabled && l.id != climb::LAYER)
        .flat_map(|l| &l.strokes)
    {
        if matches!(s.effect, TerrainEffect::Road { .. }) {
            drift = drift.max(walk_lane(
                ground,
                &s.area.polyline().collect::<Vec<_>>(),
                None,
            )?);
            lanes += 1;
        }
    }
    if lanes != 4 {
        return Err("missing valley road".into());
    }
    let Channels {
        length,
        fall,
        min_depth,
        count,
        tributaries,
    } = channels(cook, ground)?;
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
    let hike = hike(cook, ground, false)?;
    let triangles = cook
        .surface()
        .grid()
        .tiles()
        .filter_map(|tile| ground.detail.tile(tile))
        .map(|t| t.triangles().len())
        .sum::<usize>();
    Ok(json!({
        "river_m":length,"fall_m":fall,"tributaries":tributaries,"gullies":gullies(cook,ground)?,
        "river_samples":count,"minimum_depth_m":min_depth,"passage":stream_passage(ground)?,
        "blocks":solids,"houses":FARMS.len(),"terrain_triangles":triangles,
        "grounded_rock_lods": grounded_rock_lods(ground)?,
        "connecting_lanes": lanes, "max_lane_deviation_m": drift,
        "hike": hike,
        "decks":decks::inspect(ground)?,
        "crossing_lateral_error_m":crossing(ground)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rock_contact_uses_drawn_vertices_and_the_local_slope() {
        let mesh = RockMesh {
            positions: vec![-Vec3::X, Vec3::X, Vec3::Z, -Vec3::Y],
            triangles: vec![[0, 1, 2]],
        };
        let pose = RockPose {
            center: Vec3::new(4., 2.5, 0.),
            size: Vec3::new(1.5, 1., 1.),
            yaw: 0.,
            tilt: 0.,
        };
        assert!(crosses_bed(&mesh, pose, |[x, _]| Some(x * 0.5)));
        // Only the unreferenced vertex reaches this lower, flat bed.
        assert!(!crosses_bed(&mesh, pose, |_| Some(2.)));
        assert!(!crosses_bed(&mesh, pose, |_| Some(3.)));
    }
}
