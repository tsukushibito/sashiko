use super::{assets::Assets, *};
use sashiko::{
    physics::{BodyKind, CapsuleMotor},
    space::MotionInput,
};

mod traction;

pub(super) fn level_ground() -> Result<(PhysicsWorld, ThirdPerson)> {
    ground(0.)
}

fn ground(pitch: f32) -> Result<(PhysicsWorld, ThirdPerson)> {
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let slope = Rotation3::from_axis_angle(Vec3::X, pitch)?;
    world.add_box(
        Pose3::new(slope.rotate_vector(-Vec3::Y), slope),
        Vec3::new(100., 1., 100.),
        BodyKind::Fixed,
    )?;
    let driver = ThirdPerson::new(
        CapsuleMotor::new(0.32, 1.78, 0.38, 0.85, 0.36)?,
        0.,
        MotionSettings::default(),
        Traveller::roll(),
    )?;
    Ok((world, driver))
}

#[test]
fn explicit_override_rejects_a_missing_local_model() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(Assets::local(&root.join("no-traveller-here")).is_err());
}

#[test]
fn level_stops_recover_the_authored_weight_shift_and_foot_angles() -> Result<()> {
    let set = Traveller::motions();
    let mut idle = PoseWorkspace::all(set.rig().skeleton());
    set.clip("idle")?.sample_at(0, RATE).evaluate(&mut idle)?;
    let ankles = [set.endpoint("leg_l")?, set.endpoint("leg_r")?];
    let pelvis = idle.joint(0).unwrap()[3];
    for (speed, ticks) in [(0., 0), (WALK, 120), (WALK, 152), (3.3, 130), (6.2, 115)] {
        let (world, mut driver) = level_ground()?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::Y * 0.005;
        for tick in 0..(ticks + 144) {
            let mut input = MotionInput::default();
            if (24..24 + ticks).contains(&tick) {
                input.sprint = speed > 3.3;
                input.axes[1] = speed / if input.sprint { 6.2 } else { 3.3 };
            }
            let input = actor.balance(&world, position, &driver, input);
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, delta, false)?;
        }
        let pose = actor.pose();
        assert!(actor.feet().feet().all(|foot| foot.target.is_some()));
        let hip = pose.joint(0).unwrap()[3];
        assert!(
            (hip[0] - pelvis[0]).abs() < 0.035,
            "hip shift after {speed} m/s"
        );
        for joint in ankles {
            let start = idle.joint(joint).unwrap();
            let end = pose.joint(joint).unwrap();
            let width = start[3][0] - pelvis[0];
            let final_width = end[3][0] - hip[0];
            assert!(
                (width - final_width).abs() < 0.035,
                "stance after {speed} m/s"
            );
            let heading = |[x, _, z, _]: [f32; 4]| x.atan2(z);
            assert!(
                (heading(start[2]) - heading(end[2])).abs() < 0.05,
                "ankle after {speed} m/s"
            );
        }
    }
    Ok(())
}

#[test]
fn transitions_exclude_outstretched_capture_poses() -> Result<()> {
    let set = Traveller::motions();
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let wrists = [set.endpoint("arm_l")?, set.endpoint("arm_r")?];
    for name in set
        .names()
        .filter(|s| s.starts_with("start_") || s.starts_with("stop_"))
    {
        let clip = set.clip(name)?;
        for tick in 0..clip.timeline().frames() {
            clip.sample_at(tick as u64, RATE).evaluate(&mut pose)?;
            let [left, right] = wrists.map(|i| {
                let [x, y, z, _] = pose.joint(i).unwrap()[3];
                Vec3::new(x, y, z)
            });
            // Calibration with both arms out was previously cut into the
            // entire jog stop and part of the sprint stop and launches.
            assert!((left - right).length() < 1., "{name} at {tick}");
        }
    }
    Ok(())
}

#[test]
fn braking_on_the_lip_balances_the_mass_between_the_two_treads() -> Result<()> {
    for (sprint, ticks) in [(false, 72), (true, 40), (true, 44)] {
        let (mut world, mut driver) = level_ground()?;
        world.add_box(
            Pose3::from_translation(Vec3::new(0., 0.09, -5.6)),
            Vec3::new(2., 0.11, 1.6),
            BodyKind::Fixed,
        )?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::Y * 0.005;
        let release = 14 + ticks;
        for tick in 0..release + 90 {
            let axes = if (14..release).contains(&tick) {
                [0., 1.]
            } else {
                [0.; 2]
            };
            let input = MotionInput {
                axes,
                sprint,
                ..Default::default()
            };
            let input = actor.balance(&world, position, &driver, input);
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, delta, false)?;
            if tick >= release + 70 {
                let mut feet = actor.feet.feet();
                let a = feet.next().unwrap().sole;
                let b = feet.next().unwrap().sole;
                let (rear, front) = if a.z() > b.z() { (a, b) } else { (b, a) };
                let center = position.z() - assets().mass.centre(&actor.pose).unwrap().z();
                assert!(
                    rear.y().abs() < 0.015 && (front.y() - 0.2).abs() < 0.015,
                    "missing split stance {ticks}, {rear:?} {front:?}"
                );
                assert!(
                    front.z() + 0.02 < center && center < rear.z() - 0.02,
                    "brake {ticks} at {tick}, projected mass {center} vs {front:?} {rear:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn stride_rates_turn_and_stop_use_resolved_travel() -> Result<()> {
    let (world, mut driver) = level_ground()?;
    let mut actor = Traveller::new(0.);
    let mut position = Vec3::ZERO;
    let mut tick = |actor: &mut Traveller, forward, sprint| -> Result<()> {
        let input = MotionInput {
            axes: [0., forward],
            sprint,
            ..Default::default()
        };
        let delta = driver.step(&world, &mut position, input, None, |_| true);
        actor.advance(&world, position, &driver, delta, false)?;
        if forward == 0. {
            let gap = boot_gap(actor, &world, position)?;
            assert!(gap > -0.008, "braking with boot gap {gap}");
        }
        Ok(())
    };
    for (axis, sprint, clip) in [
        (WALK / 3.3, false, "stroll"),
        (1., false, "run"),
        (1., true, "sprint"),
    ] {
        for _ in 0..45 {
            tick(&mut actor, axis, sprint)?;
        }
        let phase = actor.actor.locomotion().sample().0;
        tick(&mut actor, axis, sprint)?;
        let delta = (actor.actor.locomotion().sample().0 - phase).rem_euclid(1.);
        let speed = delta * Traveller::motions().clip(clip)?.timeline().frames() as f64;
        assert!((0.8..=1.25).contains(&speed), "{clip} {speed}x");
    }
    let mut yaw = actor.heading();
    for i in 0..26 {
        tick(&mut actor, -1., false)?;
        let next = actor.heading();
        assert!(wrap(next - yaw).abs() < 0.25);
        if i == 9 {
            assert!((0.75..2.).contains(&next.abs()));
        }
        yaw = next;
    }
    assert!(yaw.abs() > 3.1);
    for _ in 0..25 {
        tick(&mut actor, 0., false)?;
    }
    let feet = actor.feet().feet().collect::<Vec<_>>();
    assert!(feet.iter().all(|f| f.target.is_some() && !f.limited));
    assert!((feet[0].sole.z() - feet[1].sole.z()).abs() < 0.15);
    assert!(actor.footprint.is_none());
    assert!(feet.iter().all(|f| f.sole.y().abs() < 0.01));
    Ok(())
}

#[test]
fn walk_keeps_its_vertical_arc_across_foot_changes_and_the_loop_seam() -> Result<()> {
    for slope in [-0.075, 0., 0.075] {
        let (world, mut driver) = ground(slope)?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut previous = None;
        let mut steps = 0;
        for tick in 0..260 {
            let input = MotionInput {
                axes: [0., WALK / 3.3],
                ..Default::default()
            };
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            let step = actor.advance(&world, position, &driver, delta, false)?;
            if tick < 60 {
                continue;
            }
            steps += usize::from(step);
            let feet = actor.feet();
            assert!(feet.body_tilt() < 0.001);
            assert!(feet.pelvis_shift().abs() < 0.001);
            let y = actor.pose().joint(0).unwrap()[3][1];
            if let Some(last) = previous {
                let dy: f32 = y - last;
                assert!(dy.abs() < 0.008, "slope {slope} tick {tick} hip delta {dy}");
            }
            previous = Some(y);
        }
        assert!(steps >= 5, "slope {slope} steps {steps}");
    }
    Ok(())
}

#[test]
fn flat_ground_ik_preserves_the_authored_heel_roll() -> Result<()> {
    let (world, mut driver) = level_ground()?;
    let mut actor = Traveller::new(0.);
    let mut position = Vec3::ZERO;
    let set = Traveller::motions();
    let stroll = set.clip("stroll")?;
    let mut sampled = PoseWorkspace::all(set.rig().skeleton());
    let mut raised = [0; 2];
    for tick in 0..220 {
        let input = MotionInput {
            axes: [0., WALK / 3.3],
            ..Default::default()
        };
        let delta = driver.step(&world, &mut position, input, None, |_| true);
        actor.advance(&world, position, &driver, delta, false)?;
        if tick < 60 {
            continue;
        }
        // Compare the same fractional phase. The stride clock follows
        // resolved travel and advances by slightly more than one sample.
        let phase = actor.actor.locomotion().sample().0;
        stroll.sample_phase(phase)?.evaluate(&mut sampled)?;
        for (leg, stance) in actor.stance.iter().enumerate() {
            if !stance.heel.contains(phase) || stance.forefoot.contains(phase) {
                continue;
            }
            let heel = assets().legs[leg];
            let pitch_height = |pose: &PoseWorkspace| {
                let sole = |joint, height| {
                    let m = pose.joint(joint).unwrap();
                    m[3][1] - height * m[1][1]
                };
                sole(stance.shoe.toe(), stance.shoe.toe_height()) - sole(heel.tip, heel.clearance)
            };
            let before = pitch_height(&sampled);
            let after = pitch_height(actor.pose());
            raised[leg] += usize::from(before > 0.01);
            assert!(
                after >= before - 0.002,
                "early forefoot at {phase}, leg {leg}: {before} -> {after}"
            );
        }
    }
    assert!(raised.iter().all(|&n| n > 0));
    Ok(())
}

#[test]
fn walking_rolls_onto_both_forefeet_without_snapping_to_the_slope() -> Result<()> {
    for slope in [-0.095, 0., 0.095] {
        let (world, mut driver) = ground(slope)?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut previous = [0.; 2];
        let mut locked = [false; 2];
        let mut landings = [0; 2];
        for tick in 0..340 {
            let input = MotionInput {
                axes: [0., WALK / 3.3],
                ..Default::default()
            };
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, delta, false)?;
            let phase = actor.actor.locomotion().sample().0;
            for (leg, foot) in actor.feet().feet().enumerate() {
                let stance = &actor.stance[leg];
                let ankle = actor.pose().joint(assets().legs[leg].tip).unwrap()[3];
                let toe = actor.pose().joint(stance.shoe.toe()).unwrap()[3];
                let pitch = (toe[1] - ankle[1]).atan2((toe[0] - ankle[0]).hypot(toe[2] - ankle[2]));
                let planted = foot.target.is_some();
                if tick >= 60 && (phase - stance.heel.start).rem_euclid(1.) < 0.18 {
                    let change: f32 = pitch - previous[leg];
                    assert!(
                        change.abs() < 0.14,
                        "slope {slope} tick {tick} leg {leg} pitch delta {change}"
                    );
                    if planted && !locked[leg] {
                        assert!(stance.forefoot.contains(phase));
                        landings[leg] += 1;
                    }
                }
                previous[leg] = pitch;
                locked[leg] = planted;
            }
        }
        assert!(
            landings.iter().all(|&n| n >= 4),
            "slope {slope} landings {landings:?}"
        );
    }
    Ok(())
}

// Measure each toe from the actual skin, independently of the probes used for IK.
fn toe_lengths() -> [f32; 2] {
    static LENGTHS: std::sync::OnceLock<[f32; 2]> = std::sync::OnceLock::new();
    *LENGTHS.get_or_init(|| {
        let set = Traveller::motions();
        let mesh = Traveller::mesh().unwrap();
        ["toe_l", "toe_r"].map(|name| {
            let toe = set
                .rig()
                .bind_pose()
                .joint(set.endpoint(name).unwrap())
                .unwrap()[3];
            let mut length = 0_f32;
            for v in &mesh.skin().vertices {
                let [x, y, z] = v.surface.position;
                if x * toe[0] > 0. && y < 0.012 {
                    length = length.max(z - toe[2]);
                }
            }
            assert!(length > 0.);
            length
        })
    })
}

#[test]
fn slow_walk_clears_the_ground_as_the_swing_foot_passes() -> Result<()> {
    let (world, mut driver) = level_ground()?;
    let mut actor = Traveller::new(0.);
    let mut position = Vec3::ZERO;
    let mut checked = [0; 2];
    for tick in 0..220 {
        let input = MotionInput {
            axes: [0., 0.23],
            ..Default::default()
        };
        let delta = driver.step(&world, &mut position, input, None, |_| true);
        actor.advance(&world, position, &driver, delta, false)?;
        if tick < 40 {
            continue;
        }
        let phase = actor.actor.locomotion().sample().0;
        for (leg, stance) in actor.stance.iter().enumerate() {
            let t = (phase - leg as f64 * 0.5).rem_euclid(1.);
            if (0.73..0.81).contains(&t) {
                let toe = actor.pose().joint(stance.shoe.toe()).unwrap();
                let tip = position.y() + toe[3][1] - toe[1][1] * stance.shoe.toe_height()
                    + toe[2][1] * toe_lengths()[leg];
                assert!(tip > 0.01, "leg {leg} phase {t} toe height {tip}");
                checked[leg] += 1;
            }
        }
    }
    assert!(checked.iter().all(|n| *n > 0));
    Ok(())
}

// Measure the evaluated ankle and toe, independently of the probe
// targets. A lost lock or a lifted pelvis must not hide an intersection.
fn boot_gaps(actor: &Traveller, world: &PhysicsWorld, position: Vec3) -> Result<[f32; 2]> {
    let frame = Pose3::new(
        position,
        Rotation3::from_axis_angle(Vec3::Y, std::f32::consts::PI - actor.heading())?,
    );
    let mut gaps = [f32::INFINITY; 2];
    for (leg, foot) in actor.feet().feet().enumerate() {
        let stance = &actor.stance[leg];
        let toe = actor.pose().joint(stance.shoe.toe()).unwrap();
        let point = |i: usize| Vec3::new(toe[i][0], toe[i][1], toe[i][2]);
        let ball = frame.transform_point(point(3) - point(1) * stance.shoe.toe_height());
        let tip = ball + frame.transform_vector(point(2)) * toe_lengths()[leg];
        let heel = foot.sole + (foot.sole - ball) * 0.4;
        for p in [heel, foot.sole, ball, tip] {
            let hit = sashiko::animation::footing::probe(world, p, 0.45, 0.8)
                .ok_or("shoe outside test floor")?;
            gaps[leg] = gaps[leg].min(p.y() - hit.point.y());
        }
    }
    Ok(gaps)
}

fn boot_gap(actor: &Traveller, world: &PhysicsWorld, position: Vec3) -> Result<f32> {
    let [left, right] = boot_gaps(actor, world, position)?;
    Ok(left.min(right))
}

#[test]
fn both_legs_clear_the_slope_through_stance_and_swing() -> Result<()> {
    for (slope, lateral) in [(25., false), (-25., false), (18., true), (-18., true)] {
        let (world, mut driver) = ground(f32::to_radians(slope))?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut last = 0.;
        let mut locks = [0; 2];
        let mut free = [0; 2];
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        for tick in 0..260 {
            let input = MotionInput {
                axes: [0., WALK / 3.3],
                look_at: lateral.then_some(position + Vec3::X * 10.),
                ..Default::default()
            };
            let step = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, step, false)?;
            let hip = position.y() + actor.pose().joint(0).unwrap()[3][1];
            if tick > 60 {
                let gap = boot_gap(&actor, &world, position)?;
                low = low.min(gap);
                high = high.max(gap);
                assert!(
                    (hip - last).abs() < 0.024,
                    "{slope} deg tick {tick} hip {last} -> {hip}"
                );
                assert!(actor.feet().body_tilt() < 0.001);
                for (leg, foot) in actor.feet().feet().enumerate() {
                    if let Some(pin) = foot.target {
                        assert!((pin - foot.sole).length() < 0.001);
                        locks[leg] += 1;
                    } else if foot.weight == 0. {
                        free[leg] += 1;
                    }
                }
            }
            last = hip;
        }
        println!("{slope} deg min={low} max={high} locked={locks:?}, free={free:?}");
        assert!(low > -0.012 && high < 0.05, "{slope} deg gap {low}..{high}");
        assert!(locks.iter().chain(&free).all(|&n| n > 0));
    }
    Ok(())
}

#[test]
fn stepping_over_a_curb_does_not_drop_the_body_or_retrigger_a_jump() -> Result<()> {
    for (start, height) in [(4., 0.2), (4.4, 0.2), (5., 0.2), (4., 0.3)] {
        let (mut world, mut driver) = level_ground()?;
        world.add_box(
            Pose3::from_translation(Vec3::new(0., height * 0.5 - 0.01, -start - 1.6)),
            Vec3::new(1.4, height * 0.5 + 0.01, 1.6),
            BodyKind::Fixed,
        )?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut soles = [Vec3::ZERO; 2];
        let mut top = 0_f32;
        let mut last = 0.;
        let mut low = f32::INFINITY;
        for tick in 0..460 {
            let input = MotionInput {
                axes: [0., WALK / 3.3],
                ..Default::default()
            };
            let step = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, step, false)?;
            for (previous, foot) in soles.iter_mut().zip(actor.feet().feet()) {
                if tick > 60 {
                    let delta = (foot.sole - *previous).length();
                    assert!(
                        delta < 0.15,
                        "curb {start} height {height} tick {tick} sole moved {delta}"
                    );
                }
                *previous = foot.sole;
            }
            top = top.max(position.y());
            let hip = position.y() + actor.pose().joint(0).unwrap()[3][1];
            if tick > 60 {
                low = low.min(boot_gap(&actor, &world, position)?);
                assert_eq!(
                    actor.state(),
                    TravelState::Ground,
                    "curb {start} tick {tick}"
                );
                assert!(
                    (hip - last).abs() < 0.05,
                    "curb {start} tick {tick} hip {last} -> {hip}"
                );
            }
            last = hip;
        }
        assert!(top > height - 0.01 && position.y() < 0.02 && position.z() < -start - 3.2);
        assert!(low > -0.015, "curb {start} gap {low}");
    }
    Ok(())
}

#[test]
fn stopping_near_a_riser_clears_the_lip_and_returns_both_boots_to_rest() -> Result<()> {
    for (brake, height) in [
        (165, 0.2),
        (173, 0.2),
        (181, 0.2),
        (187, 0.2),
        (191, 0.2),
        (193, 0.1),
        (193, 0.2),
        (193, 0.3),
        (201, 0.2),
        (350, 0.2),
        (389, 0.2),
    ] {
        let (mut world, mut driver) = level_ground()?;
        world.add_box(
            Pose3::from_translation(Vec3::new(0., height * 0.5 - 0.01, -5.6)),
            Vec3::new(1.4, height * 0.5 + 0.01, 1.6),
            BodyKind::Fixed,
        )?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut released = position;
        for tick in 0..brake + 75 {
            let input = MotionInput {
                axes: [0., if tick < brake { WALK / 3.3 } else { 0. }],
                ..Default::default()
            };
            if tick == brake {
                released = position;
            }
            let input = actor.balance(&world, position, &driver, input);
            let step = driver.step(&world, &mut position, input, None, |_| true);
            actor.advance(&world, position, &driver, step, false)?;
            if tick < brake {
                continue;
            }
            assert!((released.z() - position.z()).abs() < 0.36);
            let gaps = boot_gaps(&actor, &world, position)?;
            if tick >= brake + 55 {
                // A stationary capsule on the rounded corner can have
                // two locked feet entirely ahead of its centre of mass.
                let distance = -position.z();
                let correct_tread = match brake {
                    165 | 173 => distance < 3.79,
                    350 | 389 => distance > 7.38,
                    _ => (4.045..4.25).contains(&distance),
                };
                assert!(
                    correct_tread,
                    "brake {brake} height {height} stopped at {distance}"
                );
                let pelvis = actor.pose().joint(0).unwrap()[3];
                let center = distance + pelvis[2];
                let mut front = f32::NEG_INFINITY;
                let mut rear = f32::INFINITY;
                for (foot, stance) in actor.feet().feet().zip(actor.stance) {
                    let toe = actor.pose().joint(stance.shoe.toe()).unwrap()[3];
                    let ball = distance + toe[2];
                    let heel = -foot.sole.z() + (-foot.sole.z() - ball) * 0.4;
                    // Only credit the part of the sole above this tread.
                    let top = (4.0..7.2).contains(&distance);
                    front = front.max(if top { ball.min(7.2) } else { ball });
                    rear = rear.min(if top { heel.max(4.) } else { heel });
                }
                assert!(
                    rear + 0.015 < center && center < front - 0.015,
                    "brake {brake} height {height} support {rear}..{front} center {center}"
                );
            }
            for (foot, gap) in actor.feet().feet().zip(gaps) {
                assert!(gap > -0.012, "brake {brake} tick {tick} gap {gap}");
                if tick >= brake + 55 {
                    assert!(
                        foot.target.is_some() && !foot.limited && gap < 0.012,
                        "brake {brake} tick {tick} gap {gap} {foot:?}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn jump_releases_the_feet_and_recovers_ground_contact_without_a_second_drop() -> Result<()> {
    let (world, mut driver) = level_ground()?;
    let mut actor = Traveller::new(0.);
    let mut position = Vec3::ZERO;
    let mut last = 0.;
    let mut airborne = false;
    let mut landed = false;
    let mut resumed = false;

    for tick in 0..200 {
        let input = MotionInput {
            axes: [0., WALK / 3.3],
            jump: tick == 60,
            ..Default::default()
        };
        let step = driver.step(&world, &mut position, input, None, |_| true);
        let emitted = actor.advance(&world, position, &driver, step, false)?;
        let hip = position.y() + actor.pose().joint(0).unwrap()[3][1];
        match actor.state() {
            TravelState::Takeoff | TravelState::Airborne => {
                assert!(!emitted && actor.feet().feet().all(|f| f.target.is_none()));
                airborne |= actor.state() == TravelState::Airborne;
            }
            TravelState::Landing => {
                assert!(airborne);
                let gap = boot_gap(&actor, &world, position)?;
                assert!(gap > -0.01, "landing tick {tick} gap {gap}");
                assert!(
                    (hip - last).abs() < 0.10,
                    "landing tick {tick} hip {last} -> {hip}"
                );
                landed = true;
            }
            TravelState::Ground => resumed |= landed && emitted,
        }
        last = hip;
    }
    assert!(airborne && landed && resumed);
    Ok(())
}

#[test]
fn resonance_marker_follows_the_deferred_reach_once() -> Result<()> {
    let (world, mut driver) = level_ground()?;
    let mut actor = Traveller::new(0.);
    let mut position = Vec3::ZERO;
    let mut peaks = vec![];
    for t in 0..100 {
        let input = MotionInput {
            dodge: t == 2,
            ..Default::default()
        };
        let delta = driver.step(&world, &mut position, input, None, |_| true);
        actor.advance(&world, position, &driver, delta, t == 39)?;
        if actor.resonance == 1. {
            peaks.push(actor.tick());
        }
    }
    assert_eq!(peaks, [2 + 46 + 16]);
    actor.reset(0.);
    assert_eq!(actor.resonance, 0.);
    Ok(())
}

#[test]
fn stance_at_game_speeds_survives_directional_blending() -> Result<()> {
    for (axes, sprint) in [
        ([0., WALK / 3.3], false),
        ([0., 1.], false),
        ([0., 1.], true),
        ([0., -1.], false),
        ([-1., 0.], false),
        ([1., 0.], false),
        ([0.7, 0.7], false),
        ([0., -1.], true),
        ([1., 0.], true),
        ([0.5, 0.], false),
        ([0., 0.2], false),
        ([0., -0.2], false),
        ([0.7, -0.7], false),
        ([0.7, -0.7], true),
        ([0.7, 0.7], true),
        ([0.48, 0.56], true),
    ] {
        let (world, mut driver) = level_ground()?;
        let mut actor = Traveller::new(0.);
        let mut position = Vec3::ZERO;
        let mut first = [None; 2];
        let mut locks = 0usize;
        let mut steps = 0;
        let mut frames = 0;
        let mut limited = 0;
        let mut worst = 0_f32;
        for _ in 0..300 {
            let input = MotionInput {
                axes,
                sprint,
                look_at: Some(position - Vec3::Z),
                ..Default::default()
            };
            let delta = driver.step(&world, &mut position, input, None, |_| true);
            let emitted = actor.advance(&world, position, &driver, delta, false)?;
            if let Some(step) = actor.footprint {
                assert!(
                    actor
                        .feet()
                        .feet()
                        .any(|f| f.target.is_some() && step == f.sole)
                );
            }
            steps += usize::from(emitted);
            for (leg, foot) in actor.feet().feet().enumerate() {
                if let Some(target) = foot.target {
                    if first[leg].is_none() {
                        locks += 1;
                        first[leg] = Some(target);
                    }
                    worst = worst.max((foot.sole - first[leg].unwrap()).length());
                    limited += usize::from(foot.limited);
                    frames += 1;
                } else {
                    first[leg] = None;
                }
            }
        }
        println!(
            "{axes:?} sprint={sprint} steps={steps} locks={locks} frames={frames} limited={limited} slip={worst}"
        );
        assert!(steps > 0 && frames > 0 && locks.abs_diff(steps) <= 1);
        assert_eq!(limited, 0);
        assert!(worst < 0.001);
    }
    Ok(())
}

#[test]
fn level_ground_tracks_the_authored_roll_exactly_once() -> Result<()> {
    let (world, mut driver) = level_ground()?;
    let mut actor = Traveller::new(0.);
    let mut feet = Vec3::ZERO;
    driver.step(&world, &mut feet, MotionInput::default(), None, |_| true);
    let timeline = Traveller::motions().clip("evade")?.timeline();
    assert_eq!(timeline.frames(), 46);
    for i in 1..=46 {
        let resolved = driver.step(
            &world,
            &mut feet,
            MotionInput {
                axes: [0., 1.],
                dodge: i == 1,
                ..Default::default()
            },
            None,
            |_| true,
        );
        assert!(!actor.advance(&world, feet, &driver, resolved, false)?);
        let expected = timeline.phase_motion(0., f64::from(i) / 46.)?.translation[2];
        assert!((f64::from(feet.z()) + expected).abs() < 1e-5);
    }
    Ok(())
}
