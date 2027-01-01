//! A successful walk down the centre can miss dirt or grass poking
//! through the shoulders, or a missing board near a rail.
use super::*;

pub(super) fn inspect(ground: &Ground) -> Result<Value> {
    // Survey the common width of all boards on a 2 cm grid. Cast only
    // inside the posts. The walking probe must hit the deck, not a sill.
    let village = sample(ground, [66., DECK, 0.], Vec3::X, [950, 174], 1.44)?;
    let path = sample(ground, climb::CROSSING, -Vec3::Z, [1020, 90], 0.7)?;
    Ok(json!({"village":village, "path":path}))
}

fn sample(
    ground: &Ground,
    centre: [f32; 3],
    along: Vec3,
    [rows, cols]: [i32; 2],
    half_lane: f32,
) -> Result<Value> {
    let meadow = ground.scene.meadow.as_ref().ok_or("missing meadow")?;
    let across = along.cross(Vec3::Y);
    let mut clearance = f32::INFINITY;
    let mut supports = 0;
    let offset = |i, n| (2 * i + 1 - n) as f32 * 0.01;
    for i in 0..rows {
        let line = Vec3::from(centre) + along * offset(i, rows);
        for j in 0..cols {
            let side = offset(j, cols);
            let p = line + across * side;
            let xz = [p.x(), p.z()];
            let bed = ground.detail.height(xz).ok_or("missing riverbed")?;
            let gap = p.y() - bed;
            // Allow for the crown and adze marks below the collision plane.
            if gap < 0.004 {
                return Err(format!("soil at {bed} intrudes on deck at {p:?}").into());
            }
            clearance = clearance.min(gap);
            if (i % 10 == 0 || i == rows - 1)
                && (j % 10 == 0 || j == cols - 1)
                && !meadow.at(xz).excluded
            {
                return Err(format!("grass roots on deck at {p:?}").into());
            }
            if side.abs() < half_lane {
                let hit = ground.ray(p + Vec3::Y * 0.45, -Vec3::Y * 0.75);
                if hit.is_none_or(|q| (q.y() - p.y()).abs() > 0.0001) {
                    return Err(format!("uneven bridge support at {p:?}, got {hit:?}").into());
                }
                supports += 1;
            }
        }
    }
    Ok(json!({"samples":rows*cols, "minimum_clearance_m":clearance, "supports":supports}))
}
