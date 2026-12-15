//! Check the actual soles after IK, independently of the solver's lock state.
use super::{
    MotionInput, Pose3, PoseWorkspace, Result, Rotation3, Traveller, Vec3, WALK, level_ground,
};
use std::path::PathBuf;

struct Point {
    side: usize,
    bind: [(usize, f32, [f32; 3]); 4],
    last: Vec3,
}

fn boots() -> Result<Vec<Point>> {
    let folder =
        PathBuf::from(std::env::var_os("SASHIKO_TEST_TRAVELLER").ok_or("missing local model")?);
    let mesh = Traveller::motions().load_mesh(|name| std::fs::read(folder.join(name)))?;
    let skin = mesh.skin();
    // Erika stands with feet apart in the bind pose. Keep the full lower
    // 20 cm, including the toe and heel edges that can roll onto the floor.
    let mut points = Vec::new();
    for v in &skin.vertices {
        let [x, y, z] = v.surface.position;
        if y < 0.20 {
            points.push(Point {
                side: usize::from(x < 0.),
                bind: std::array::from_fn(|i| {
                    let slot = usize::from(v.joints[i]);
                    let p = skin.inverse_bind[slot].map(|[a, b, c, d]| a * x + b * y + c * z + d);
                    (skin.joints[slot] as usize, v.weights[i], p)
                }),
                last: Vec3::ZERO,
            });
        }
    }
    Ok(points)
}

impl Point {
    fn skinned(&self, pose: &PoseWorkspace) -> Vec3 {
        let mut p = Vec3::ZERO;
        for (joint, weight, [x, y, z]) in self.bind {
            if weight > 0. {
                let m = pose.joint(joint).unwrap();
                let at = |i: usize| m[3][i] + x * m[0][i] + y * m[1][i] + z * m[2][i];
                p += Vec3::new(at(0), at(1), at(2)) * weight;
            }
        }
        p
    }
}

/// Mean over shoe contacts in the first half second of a cut. Taking the
/// least moving point per shoe permits a heel-to-toe roll on a planted foot.
fn turn(points: &mut [Point], speed: f32, cut: usize, angle: f32) -> Result<(f32, usize, f32)> {
    let (world, mut driver) = level_ground()?;
    let mut actor = Traveller::new(0.);
    let mut position = Vec3::Y * 0.005;
    let sprint = speed > 3.3;
    let stick = speed / if sprint { 6.2 } else { 3.3 };
    let (x, z) = angle.to_radians().sin_cos();
    let future = [x, z].map(|v| if v.abs() < 1e-5 { 0. } else { v * stick });
    let (mut total, mut contacts, mut grounded) = (0., 0usize, 0);
    let mut previous = [0.; 2];
    let mut peak = 0_f32;
    for tick in 0..cut + 30 {
        let axes = if tick < 16 {
            [0.; 2]
        } else if tick < cut {
            [0., stick]
        } else {
            future
        };
        let input = MotionInput {
            axes,
            sprint,
            ..Default::default()
        };
        let input = actor.balance(&world, position, &driver, input);
        let delta = driver.step(&world, &mut position, input, None, |_| true);
        actor.advance(&world, position, &driver, delta, false)?;
        if tick + 1 < cut {
            continue;
        }
        let rotation = Rotation3::from_axis_angle(Vec3::Y, std::f32::consts::PI - actor.heading())?;
        let frame = Pose3::new(position, rotation);
        let mut least = [f32::INFINITY; 2];
        let mut low = f32::INFINITY;
        for point in &mut *points {
            let p = frame.transform_point(point.skinned(actor.pose()));
            let last = std::mem::replace(&mut point.last, p);
            low = low.min(p.y());
            if tick >= cut && p.y().abs() < 0.008 && last.y().abs() < 0.008 {
                let d = p - last;
                least[point.side] = least[point.side].min(Vec3::new(d.x(), 0., d.z()).length());
            }
        }
        assert!(
            low > -0.008,
            "boot below floor at {speed} m/s, {angle}°, tick {tick}"
        );
        grounded += usize::from(tick >= cut && low < 0.008);
        for ((last, foot), distance) in previous.iter_mut().zip(actor.feet().feet()).zip(least) {
            if distance.is_finite() {
                // A high IK weight can precede the actual pin by one tick.
                // Catch that last skid even if the rest of the stance is still.
                if *last > 0.9 && foot.weight > 0.9 {
                    peak = peak.max(distance);
                }
                total += distance;
                contacts += 1;
            }
            *last = foot.weight;
        }
    }
    assert!(contacts > 0);
    Ok((total * 1000. / contacts as f32, grounded, peak * 1000.))
}

#[test]
#[ignore = "requires SASHIKO_TEST_TRAVELLER pointing to the local Erika conversion"]
fn turns_keep_boot_travel_below_the_two_pivot_baseline() -> Result<()> {
    let mut points = boots()?;
    // Keep a substantial margin to the old 19.9 / 20.5 / 25.6 mm per tick.
    // Also limit lost ground contact so lifting the feet cannot win the test.
    for (speed, period, limit, contact) in [
        (WALK, 65., 11., 0.95),
        (3.3, 43., 13., 0.64),
        (6.2, 39., 16., 0.57),
    ] {
        let (mut sum, mut grounded, mut cases) = (0., 0, 0);
        let mut peak = 0_f32;
        for phase in 0..8 {
            let cut = 96 + (period * phase as f32 / 8.).round_ties_even() as usize;
            for angle in [-60., 60., -90., 90., -135., 135., -179., 179., 180.] {
                let (mm, ticks, loaded) = turn(&mut points, speed, cut, angle)?;
                sum += mm;
                peak = peak.max(loaded);
                grounded += ticks;
                cases += 1;
            }
        }
        let mean = sum / cases as f32;
        let fraction = grounded as f32 / (30 * cases) as f32;
        println!(
            "{speed} m/s, {cases} cuts, {mean:.2} mm/tick, loaded peak {peak:.1}, grounded {:.1}%",
            fraction * 100.
        );
        assert!(
            mean < limit && fraction > contact,
            "{speed} m/s: {mean}, {fraction}"
        );
        assert!(
            peak < 35.,
            "{speed} m/s, loaded boot slid {peak} mm in a tick"
        );
    }
    Ok(())
}
