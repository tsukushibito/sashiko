#![cfg(all(feature = "animation", feature = "physics"))]
use sashiko::{
    animation::{
        AnimationLibrary, MotionSet, PoseWorkspace,
        character::{FootContact, FootPlacement, FootSupport, FootTarget, LegChain, PlantSettings},
        footing::{self, FootShape, FootTrack},
    },
    math::{Pose3, Rotation3, Vec3},
    physics::{BodyKind, ColliderId, PhysicsWorld},
};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
fn a_single_curve_plants_the_shoe_only_on_its_own_rig() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l"])?;
    let toe = set.endpoint("toe_l")?;
    assert!(FootShape::new(set.rig().bind_pose(), toe, f32::NAN, 0.04).is_err());
    assert!(FootShape::new(set.rig().bind_pose(), usize::MAX, 0.08, 0.04).is_err());
    let shoe = FootShape::new(set.rig().bind_pose(), toe, 0.08, 0.04)?;
    let (other, _) = actor("traveller", &["leg_l"])?;
    let frame = Pose3::from_translation(Vec3::ZERO);
    assert!(
        shoe.sample(&PoseWorkspace::all(other.rig().skeleton()), frame)
            .is_none()
    );
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    world.add_box(
        Pose3::from_translation(-Vec3::Y),
        Vec3::new(1., 1., 1.),
        BodyKind::Fixed,
    )?;
    let mut track = FootTrack::default();
    for i in 0..8 {
        set.clip("idle")?
            .sample_phase(f64::from(i) / 60.)?
            .evaluate(&mut pose)?;
        let stance = shoe.sample(&pose, frame).unwrap().plant(1.);
        placement.advance(&mut pose, frame, |_, p| {
            stance.target(p, &world, &mut track, None)
        })?;
    }
    let foot = placement.feet().next().unwrap();
    assert!(foot.target.is_some() && foot.weight > 0.99);
    Ok(())
}

#[test]
fn real_strides_maintain_stance_and_report_unreachable_drops_without_stretch() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l", "leg_r"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let (ground, _) = world.add_box(
        Pose3::from_translation(-Vec3::Y * 0.1),
        Vec3::new(2., 0.1, 10.),
        BodyKind::Fixed,
    )?;
    for gait in ["walk", "run"] {
        let clip = set.clip(gait)?;
        let timeline = clip.timeline();
        let contacts = [
            timeline.contact(set.endpoint("leg_l")?).unwrap(),
            timeline.contact(set.endpoint("leg_r")?).unwrap(),
        ];
        let mut first = [None; 2];
        let mut worst = 0_f32;
        let mut planted = 0;
        placement.reset();
        for tick in 0..timeline.frames() * 2 {
            let phase = tick as f64 / timeline.frames() as f64;
            let travel = timeline.phase_motion(0., phase)?.translation;
            let location = Pose3::from_translation(travel.map(|v| v as f32).into());
            clip.sample_phase(phase.fract())?.evaluate(&mut pose)?;
            placement.advance(&mut pose, location, |i, sole| {
                if contacts[i].contains(phase) {
                    footing::probe(&world, sole, 0.4, 0.4).map(FootTarget::Plant)
                } else {
                    None
                }
            })?;
            for (i, foot) in placement.feet().enumerate() {
                if let Some(target) = foot.target {
                    let anchor = *first[i].get_or_insert(target);
                    worst = worst.max((foot.sole - anchor).length());
                    planted += 1;
                } else {
                    first[i] = None;
                }
            }
        }
        println!("{gait} {planted} locked samples, max {worst:.8} m");
        assert!(planted > 20 && worst < 0.01);
    }
    placement.reset();
    world.set_pose(ground, Pose3::from_translation(-Vec3::Y * 0.51))?;
    set.clip("idle")?.sample_phase(0.)?.evaluate(&mut pose)?;
    let shin = |pose: &PoseWorkspace| {
        let pos = |i| {
            let [x, y, z, _] = pose.joint(i).unwrap()[3];
            Vec3::new(x, y, z)
        };
        let path = set.chain("leg_l").unwrap();
        (pos(path[2]) - pos(path[1])).length()
    };
    let before = shin(&pose);
    placement.advance(&mut pose, Pose3::IDENTITY, |_, sole| {
        footing::probe(&world, sole, 0.1, 0.5).map(FootTarget::Plant)
    })?;
    assert!(placement.feet().all(|f| f.limited));
    assert!((before - shin(&pose)).abs() < 1e-5);
    Ok(())
}

fn actor(name: &str, legs: &[&str]) -> Result<(MotionSet, FootPlacement<ColliderId>)> {
    let folder =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../verification/fixtures/characters");
    let set = AnimationLibrary::new(50_000).open(&folder.join(format!("{name}.json")), &[])?;
    let chains = legs
        .iter()
        .map(|&role| {
            let pole = if role.starts_with("front") {
                -Vec3::Z
            } else {
                Vec3::Z
            };
            Ok(LegChain::from_chain(
                set.rig().bind_pose(),
                set.chain(role)?,
                pole,
            )?)
        })
        .collect::<Result<Vec<_>>>()?;
    let placement = FootPlacement::new(
        set.rig().bind_pose(),
        PlantSettings {
            pelvis: set.chain("body")?[0],
            max_shift: 0.16,
            max_tilt: 0.22,
            max_lock_distance: 0.5,
            max_lock_angle: 0.55,
            release_ticks: 4,
        },
        &chains,
    )?;
    Ok((set, placement))
}

#[test]
fn rolling_foot_follows_height_for_one_tick_without_locking_or_flattening() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let ankle = set.endpoint("leg_l")?;
    let mut sole = Vec3::ZERO;
    for height in [Some(0.03), None] {
        set.clip("walk")?.sample_phase(0.45)?.evaluate(&mut pose)?;
        let before = pose.joint(ankle).unwrap();
        placement.advance(&mut pose, Pose3::IDENTITY, |_, point| {
            sole = point;
            height.map(|height| FootTarget::Roll {
                pivot: point,
                rotation: Rotation3::IDENTITY,
                translation: Vec3::Y * height,
                contact: None,
            })
        })?;
        let foot = placement.feet().next().unwrap();
        let expected = sole + Vec3::Y * height.unwrap_or_default();
        assert!((foot.sole - expected).length() < 1e-5);
        assert!(foot.target.is_none() && !foot.limited && foot.weight == 0.);
        assert_eq!(placement.pelvis_shift(), 0.);
        assert_eq!(placement.body_tilt(), 0.);
        assert_eq!(&pose.joint(ankle).unwrap()[..3], &before[..3]);
    }
    Ok(())
}

#[test]
fn an_unreachable_rolling_lock_releases_until_the_next_stance() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let (_, id) = world.add_box(Pose3::IDENTITY, Vec3::new(1., 0.1, 1.), BodyKind::Fixed)?;
    let mut previous = 1.;
    for tick in 0..8 {
        set.clip("walk")?.sample_phase(0.45)?.evaluate(&mut pose)?;
        // The platform drops out of reach, then immediately comes back.
        let travel = if tick == 1 { -0.36 } else { 0. };
        placement.advance(&mut pose, Pose3::IDENTITY, |_, sole| {
            Some(FootTarget::Roll {
                pivot: sole,
                rotation: Rotation3::IDENTITY,
                translation: Vec3::Y * 0.02,
                contact: Some(FootContact {
                    bounds: None,
                    yaw: 0.,
                    support: FootSupport {
                        id,
                        pose: Pose3::from_translation(Vec3::Y * travel),
                        point: sole + Vec3::Y * (0.02 + travel),
                        normal: Vec3::Y,
                    },
                    weight: if tick == 6 { 0. } else { 1. },
                    compression: 0.,
                }),
            })
        })?;
        let foot = placement.feet().next().unwrap();
        assert_eq!(
            foot.target.is_some(),
            matches!(tick, 0 | 7),
            "{tick} {foot:?}"
        );
        if (1..=3).contains(&tick) {
            assert!(foot.weight > 0. && foot.weight < previous);
        } else if (4..=6).contains(&tick) {
            assert_eq!(foot.weight, 0.);
        }
        previous = foot.weight;
    }
    Ok(())
}

#[test]
fn a_releasing_boot_follows_the_new_height_and_keeps_the_authored_roll() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let (_, id) = world.add_box(
        Pose3::from_translation(-Vec3::Y * 0.1),
        Vec3::new(1., 0.1, 1.),
        BodyKind::Fixed,
    )?;
    let mut pinned = None;
    for (tick, weight) in [0., 0.5, 1., 1., 0.5, 0.].into_iter().enumerate() {
        set.clip("walk")?.sample_phase(0.45)?.evaluate(&mut pose)?;
        let actor = Pose3::from_translation(Vec3::Z * (tick as f32 * 0.01));
        let mut expected = Vec3::ZERO;
        let rise = if tick >= 4 { 0.12 } else { 0.02 };
        placement.advance(&mut pose, actor, |_, sole| {
            expected = sole + Vec3::Y * rise;
            Some(FootTarget::Roll {
                pivot: sole,
                rotation: Rotation3::from_axis_angle(Vec3::X, 0.2).unwrap(),
                translation: Vec3::Y * rise,
                contact: Some(FootContact {
                    bounds: None,
                    yaw: 0.,
                    support: FootSupport {
                        id,
                        pose: Pose3::IDENTITY,
                        point: expected,
                        normal: Vec3::Y,
                    },
                    weight,
                    compression: 0.,
                }),
            })
        })?;
        let foot = placement.feet().next().unwrap();
        assert_eq!(foot.weight, weight);
        assert!(
            (foot.sole.y() - expected.y()).abs() < 0.002,
            "{tick} {foot:?}"
        );
        if weight == 1. {
            let anchor = *pinned.get_or_insert(foot.target.unwrap());
            assert!((foot.sole - anchor).length() < 1e-5);
        } else {
            assert!(foot.target.is_none());
        }
    }
    Ok(())
}

#[test]
fn turning_pivots_a_loaded_shoe_in_place_only_after_the_angle_limit() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let ankle = set.endpoint("leg_l")?;
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let (_, id) = world.add_box(Pose3::IDENTITY, Vec3::new(1., 0.1, 1.), BodyKind::Fixed)?;
    let mut centre = None;
    // A relaxed foot points outwards before the body starts turning.
    let toe_out = 0.38;
    let [x, y, z, _] = set.rig().bind_pose().joint(ankle).unwrap()[0];
    let initial = Rotation3::from_axis_angle(Vec3::Y, toe_out)?.rotate_vector(Vec3::new(x, y, z));
    // Unwinding a small angle should keep the new pin, with no spring back.
    for (yaw, expected) in [(0., 0.), (0.3, 0.), (0.85, 0.3), (1.25, 0.7), (1., 0.7)] {
        set.clip("walk")?.sample_phase(0.45)?.evaluate(&mut pose)?;
        let rotation = Rotation3::from_axis_angle(Vec3::Y, yaw)?;
        let pivot = centre.unwrap_or(Vec3::ZERO);
        let frame = Pose3::new(pivot - rotation.rotate_vector(pivot), rotation);
        placement.advance(&mut pose, frame, |_, sole| {
            centre.get_or_insert(sole);
            Some(FootTarget::Roll {
                pivot: sole,
                rotation: Rotation3::IDENTITY,
                translation: Vec3::ZERO,
                contact: Some(FootContact {
                    bounds: None,
                    yaw: toe_out,
                    support: FootSupport {
                        id,
                        pose: Pose3::IDENTITY,
                        point: sole,
                        normal: Vec3::Y,
                    },
                    weight: 1.,
                    compression: 0.,
                }),
            })
        })?;
        let shoe = placement.feet().next().unwrap();
        assert!(shoe.target.is_some());
        assert!((shoe.sole - centre.unwrap()).length() < 1e-5);
        let [x, y, z, _] = pose.joint(ankle).unwrap()[0];
        let axis = frame.transform_vector(Vec3::new(x, y, z));
        let turned = Rotation3::from_axis_angle(Vec3::Y, expected)?.rotate_vector(initial);
        assert!((axis - turned).length() < 1e-4);
    }
    Ok(())
}

#[test]
fn toe_off_releases_the_pinned_world_heading_over_time() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let ankle = set.endpoint("leg_l")?;
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let (_, id) = world.add_box(Pose3::IDENTITY, Vec3::new(1., 0.1, 1.), BodyKind::Fixed)?;
    let mut directions = Vec::new();
    let mut pivot = Vec3::ZERO;
    for (tick, weight) in [1., 0.98, 0.72, 0.3, 0.].into_iter().enumerate() {
        set.clip("walk")?.sample_phase(0.45)?.evaluate(&mut pose)?;
        let rotation = Rotation3::from_axis_angle(Vec3::Y, if tick == 0 { 0. } else { 1.2 })?;
        let actor = Pose3::new(pivot - rotation.rotate_vector(pivot), rotation);
        placement.advance(&mut pose, actor, |_, sole| {
            pivot = sole;
            Some(FootTarget::Roll {
                pivot,
                rotation: Rotation3::IDENTITY,
                translation: Vec3::ZERO,
                contact: Some(FootContact {
                    bounds: None,
                    yaw: 0.,
                    support: FootSupport {
                        id,
                        pose: Pose3::IDENTITY,
                        point: sole,
                        normal: Vec3::Y,
                    },
                    weight,
                    compression: 0.,
                }),
            })
        })?;
        let [x, y, z, _] = pose.joint(ankle).unwrap()[0];
        directions.push(actor.transform_vector(Vec3::new(x, y, z)));
    }
    let pinned = directions[0];
    assert!((directions[1] - pinned).length() < 0.35);
    assert!((directions[4] - pinned).length() > 0.8);
    assert!(
        directions
            .windows(2)
            .all(|pair| (pair[1] - pair[0]).length() < 0.75)
    );
    Ok(())
}

#[test]
fn heel_roll_uses_the_world_pivot_even_when_the_actor_turns() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    set.clip("walk")?.sample_phase(0.45)?.evaluate(&mut pose)?;
    let frame = Pose3::new(
        Vec3::new(2., 0.2, -3.),
        Rotation3::from_axis_angle(Vec3::Y, 1.)?,
    );
    let rotation = Rotation3::from_axis_angle(Vec3::X, 0.12)?;
    let mut expected = Vec3::ZERO;
    placement.advance(&mut pose, frame, |_, sole| {
        let pivot = sole - Vec3::Z * 0.08;
        expected = pivot + rotation.rotate_vector(sole - pivot) + Vec3::Y * 0.03;
        Some(FootTarget::Roll {
            pivot,
            rotation,
            translation: Vec3::Y * 0.03,
            contact: None,
        })
    })?;
    let foot = placement.feet().next().unwrap();
    assert!((foot.sole - expected).length() < 1e-5);
    assert!(foot.target.is_none() && !foot.limited && foot.weight == 0.);
    assert_eq!(placement.pelvis_shift(), 0.);
    Ok(())
}

#[test]
fn soles_remain_fixed_in_translating_and_turning_support_space_until_lift_off() -> Result<()> {
    for (name, clip, legs) in [
        ("traveller", "idle", &["leg_l", "leg_r"][..]),
        (
            "shepherd",
            "survey",
            &["front_l", "front_r", "hind_l", "hind_r"][..],
        ),
    ] {
        let (set, mut placement) = actor(name, legs)?;
        let mut pose = PoseWorkspace::all(set.rig().skeleton());
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let (platform, _) =
            world.add_box(Pose3::IDENTITY, Vec3::new(2., 0.1, 2.), BodyKind::Fixed)?;
        let mut local = [Vec3::ZERO; 4];
        let mut worst = 0_f32;
        for tick in 0..90 {
            let t = tick as f32 / 60.;
            let yaw = Rotation3::from_axis_angle(Vec3::Y, t * 0.65)?;
            let base = Vec3::new(2. * t, t.sin() * 0.2, 1.4 * t);
            let surface = Pose3::new(base - Vec3::Y * 0.1, yaw);
            world.set_pose(platform, surface)?;
            let player = Pose3::new(base + yaw.rotate_vector(Vec3::Z * t * 0.03), yaw);
            let action = set.clip(clip)?;
            action
                .sample_at(tick, action.timeline().sample_rate())
                .evaluate(&mut pose)?;
            placement.advance(&mut pose, player, |_, p| {
                footing::probe(&world, p, 0.4, 0.4).map(FootTarget::Plant)
            })?;
            assert_eq!(placement.feet().len(), legs.len());
            for (i, foot) in placement.feet().enumerate() {
                let point = foot.target.expect("contact was lost");
                if tick == 0 {
                    local[i] = point - surface.translation;
                }
                let expected = surface.transform_point(local[i]);
                let slip = (foot.sole - expected).length();
                worst = worst.max(slip);
                assert!(slip < 0.01, "{name} {tick}/{i} {slip} m, {foot:?}");
                // Also check the actual corrected joint, independently of reported error.
                let tip = *set.chain(legs[i])?.last().unwrap();
                let [x, y, z, _] = pose.joint(tip).unwrap()[3];
                let clearance = set.rig().bind_pose().joint(tip).unwrap()[3][1];
                let actual = player.transform_point(Vec3::new(x, y, z)) - Vec3::Y * clearance;
                assert!((actual - expected).length() < 0.01);
            }
        }
        println!("{name} worst planted error {worst:.8} m");
        for _ in 0..4 {
            set.clip(clip)?.sample_phase(0.)?.evaluate(&mut pose)?;
            placement.advance(&mut pose, Pose3::IDENTITY, |_, _| None)?;
            assert!(placement.feet().all(|f| f.target.is_none()));
        }
        assert!(placement.feet().all(|f| f.weight == 0.));
    }
    Ok(())
}

#[test]
fn slope_tilts_body_within_limit_and_replaced_support_cannot_reuse_anchor() -> Result<()> {
    let (set, mut placement) = actor("traveller", &["leg_l", "leg_r"])?;
    let mut pose = PoseWorkspace::all(set.rig().skeleton());
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let slope = Rotation3::from_axis_angle(Vec3::Z, 0.35)?;
    let (platform, _) = world.add_box(
        Pose3::new(slope.rotate_vector(-Vec3::Y * 0.1), slope),
        Vec3::new(1., 0.1, 1.),
        BodyKind::Fixed,
    )?;
    for _ in 0..15 {
        set.clip("idle")?.sample_phase(0.)?.evaluate(&mut pose)?;
        placement.advance(&mut pose, Pose3::IDENTITY, |_, sole| {
            footing::probe(&world, sole, 0.4, 0.4).map(FootTarget::Plant)
        })?;
    }
    assert!((0.18..0.221).contains(&placement.body_tilt()));
    assert!((-0.16..=0.).contains(&placement.pelvis_shift()));
    world.remove_body(platform)?;
    world.add_box(
        Pose3::from_translation(-Vec3::Y * 0.1),
        Vec3::new(1., 0.1, 1.),
        BodyKind::Fixed,
    )?;
    set.clip("idle")?.sample_phase(0.)?.evaluate(&mut pose)?;
    placement.advance(&mut pose, Pose3::IDENTITY, |_, sole| {
        footing::probe(&world, sole, 0.4, 0.4).map(FootTarget::Plant)
    })?;
    assert!(
        placement
            .feet()
            .all(|f| f.target.is_none() && f.weight < 1.)
    );
    placement.reset();
    assert_eq!(placement.pelvis_shift(), 0.);
    assert_eq!(placement.body_tilt(), 0.);
    Ok(())
}
