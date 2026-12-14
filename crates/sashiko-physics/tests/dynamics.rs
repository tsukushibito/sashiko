use sashiko_math::{Pose3, Rotation3, Vec3};
use sashiko_physics::{BodyId, BodyKind, ContactChange, Material, PhysicsWorld};

fn insert(w: &mut PhysicsWorld, pos: Vec3, lock_rotation: bool) -> BodyId {
    w.add_box(
        Pose3::from_translation(pos),
        Vec3::ONE * 0.5,
        BodyKind::Dynamic { lock_rotation },
    )
    .unwrap()
    .0
}
fn floor(w: &mut PhysicsWorld) -> BodyId {
    w.add_box(
        Pose3::from_translation(-Vec3::Y),
        Vec3::new(64., 1., 64.),
        BodyKind::Fixed,
    )
    .unwrap()
    .0
}

#[test]
fn platform_motion_transfers_velocity_and_survives_rebase_and_restore() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    let platform = floor(&mut w);
    let box_id = insert(&mut w, Vec3::Y * 0.5, true);
    for _ in 0..120 {
        w.step().unwrap();
    }
    assert!(w.sleeping(box_id).unwrap());
    for tick in 1..=120 {
        let end = Vec3::new(tick as f32 / 60., -1., 0.);
        w.move_platform(platform, end).unwrap();
        assert!(w.pose(platform).unwrap().translation.x() < end.x());
        w.step().unwrap();
        assert_eq!(w.pose(platform).unwrap().translation, end);
    }
    let pos = w.pose(box_id).unwrap().translation;
    assert!(
        pos.x() > 1.85 && pos.x() < 1.95 && (pos.y() - 0.5).abs() < 0.002,
        "{pos:?}"
    );
    w.move_platform(platform, Vec3::new(2., -0.95, 0.)).unwrap();
    w.shift_origin(Vec3::X * 2.).unwrap();
    let checkpoint = w.snapshot().unwrap();
    w.step().unwrap();
    let expected = w.state_hash();
    let p = w.pose(box_id).unwrap().translation;
    assert!((p.y() - 0.55).abs() < 0.002, "{p:?}");
    w.restore(&checkpoint).unwrap();
    w.step().unwrap();
    assert_eq!(w.state_hash(), expected);
}

#[test]
fn moving_mesh_sweeps_through_the_static_tree_in_relative_space() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let (mesh, _) = w
        .add_static_mesh(
            Pose3::from_translation(-Vec3::Y * 2.),
            &[
                Vec3::new(-4., 0., -4.),
                Vec3::new(4., 0., -4.),
                Vec3::new(0., 0., 4.),
            ],
            &[[0, 2, 1]],
        )
        .unwrap();
    let box_id = insert(&mut w, Vec3::ZERO, true);
    w.move_platform(mesh, Vec3::Y * 2.).unwrap();
    w.step().unwrap();
    let p = w.pose(box_id).unwrap().translation;
    assert!((p.y() - 2.5).abs() < 0.002, "{p:?}");
    assert!(w.velocity(box_id).unwrap().y() > 239.);
}

#[test]
fn swept_restitution_uses_incident_speed_instead_of_braking_distance() {
    for start in [0.75, 1., 2.] {
        let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        floor(&mut w);
        let b = insert(&mut w, Vec3::Y * start, true);
        w.set_material(
            b,
            Material {
                friction: 0.,
                restitution: 0.75,
            },
        )
        .unwrap();
        w.set_velocity(b, -Vec3::Y * 240., Vec3::ZERO).unwrap();
        w.step().unwrap();
        let v = w.velocity(b).unwrap();
        assert!((v.y() - 180.).abs() < 0.01, "start={start} v={v:?}");
        assert!(w.pose(b).unwrap().translation.y() >= 0.5);
    }
}

#[test]
fn stack_sleeps_as_a_group_and_wakes_when_support_disappears() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    let support = floor(&mut w);
    let stack: Vec<_> = (0..5)
        .map(|i| insert(&mut w, Vec3::Y * (0.56 + i as f32 * 1.02), false))
        .collect();
    let mut contacts = 0;
    for _ in 0..600 {
        w.step().unwrap();
        contacts += w
            .events()
            .iter()
            .filter(|e| e.change == ContactChange::Began)
            .count();
    }
    for (i, &body) in stack.iter().enumerate() {
        let p = w.pose(body).unwrap().translation;
        assert!(
            (p - Vec3::Y * (i as f32 + 0.5)).length() < 0.03,
            "{i} {p:?}"
        );
        assert!(
            w.sleeping(body).unwrap(),
            "{i} {:?}",
            w.velocity(body).unwrap()
        );
    }
    assert!(contacts >= 5);
    w.remove_body(support).unwrap();
    w.step().unwrap();
    assert!(
        w.events()
            .iter()
            .any(|e| e.change == ContactChange::Ended && e.pair.contains(&support.key()))
    );
    for _ in 0..30 {
        w.step().unwrap();
    }
    for (i, body) in stack.into_iter().enumerate() {
        assert!(w.pose(body).unwrap().translation.y() < i as f32);
    }
}

#[test]
fn fast_box_cannot_cross_thin_or_moving_obstacles() {
    for moving in [false, true] {
        let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let a = insert(&mut w, Vec3::X * (-2.), true);
        let b = if moving {
            let b = insert(&mut w, Vec3::X * 2., true);
            w.impulse(b, -Vec3::X * 900.).unwrap();
            b
        } else {
            w.add_box(Pose3::IDENTITY, Vec3::new(0.01, 2., 2.), BodyKind::Fixed)
                .unwrap()
                .0
        };
        w.impulse(a, Vec3::X * 900.).unwrap();
        w.step().unwrap();
        let x = w.pose(a).unwrap().translation.x();
        let y = w.pose(b).unwrap().translation.x();
        assert!(x <= y - if moving { 0.999 } else { 0.509 }, "{x} {y}");
        assert!(w.velocity(a).unwrap().x() <= 0.001);
    }
}

#[test]
fn off_center_impulse_rotates_only_unlocked_bodies() {
    for locked in [false, true] {
        let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let a = insert(&mut w, Vec3::ZERO, locked);
        w.impulse_at(a, Vec3::Y, Vec3::X * 0.5).unwrap();
        w.step().unwrap();
        let p = w.pose(a).unwrap();
        assert_eq!(p.rotation == Rotation3::IDENTITY, locked);
        assert_eq!(w.angular_velocity(a).unwrap().z() == 0., locked);
        if !locked {
            assert!(p.transform_vector(Vec3::X).y() > 0.04);
        }
    }
}

#[test]
fn friction_damps_sliding_and_restitution_returns_energy() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    floor(&mut w);
    let smooth = insert(&mut w, -Vec3::X * 8. + Vec3::Y * 0.5, true);
    let rough = insert(&mut w, Vec3::X * 8. + Vec3::Y * 0.5, true);
    let bouncy = insert(&mut w, Vec3::Y * 2., true);
    w.set_material(
        smooth,
        Material {
            friction: 0.,
            restitution: 0.,
        },
    )
    .unwrap();
    w.set_material(
        bouncy,
        Material {
            friction: 0.,
            restitution: 0.8,
        },
    )
    .unwrap();
    for b in [smooth, rough] {
        w.impulse(b, Vec3::Z * 2.).unwrap();
    }
    let mut upward: f32 = 0.;
    for _ in 0..60 {
        w.step().unwrap();
        upward = upward.max(w.velocity(bouncy).unwrap().y());
    }
    assert!(upward > 3.5 && upward < 4.7, "{upward}");
    assert!((w.velocity(smooth).unwrap().z() - 2.).abs() < 1.0e-4);
    assert!(w.velocity(rough).unwrap().length() < 0.001);
}

#[test]
fn distance_joint_keeps_length_then_releases() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    let pin = w
        .add_box(Pose3::IDENTITY, Vec3::ONE * 0.1, BodyKind::Fixed)
        .unwrap()
        .0;
    let b = insert(&mut w, -Vec3::Y * 2., true);
    let joint = w.add_distance_joint(pin, b, 2.).unwrap();
    w.impulse(b, Vec3::X * 1.5).unwrap();
    for _ in 0..300 {
        w.step().unwrap();
        assert!((w.pose(b).unwrap().translation.length() - 2.).abs() < 0.005);
    }
    w.remove_joint(joint).unwrap();
    assert!(w.remove_joint(joint).is_err());
    for _ in 0..60 {
        w.step().unwrap();
    }
    assert!(w.pose(b).unwrap().translation.y() < -4.);
}

fn mesh_floor(w: &mut PhysicsWorld) {
    w.add_static_mesh(
        Pose3::IDENTITY,
        &[
            Vec3::new(-5., 0., -5.),
            Vec3::new(-5., 0., 5.),
            Vec3::new(5., 0., -5.),
            Vec3::new(5., 0., 5.),
        ],
        &[[0, 1, 2], [2, 1, 3]],
    )
    .unwrap();
}

#[test]
fn box_settles_across_a_triangle_seam() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    mesh_floor(&mut w);
    let b = insert(&mut w, Vec3::Y * 2., false);
    for _ in 0..240 {
        w.step().unwrap();
    }
    assert!((w.pose(b).unwrap().translation - Vec3::Y * 0.5).length() < 0.01);
    assert!(w.sleeping(b).unwrap());
}

#[test]
fn friction_does_not_lock_rotation_when_pressure_leaves_the_face() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    floor(&mut w);
    // Sliding on a wide base permits a resultant through the centre of
    // mass. The same friction on a tall narrow box must generate torque.
    let mut slide = |x, half: Vec3| {
        let id = w
            .add_box(
                Pose3::from_translation(Vec3::new(x, half.y(), 0.)),
                half,
                BodyKind::Dynamic {
                    lock_rotation: false,
                },
            )
            .unwrap()
            .0;
        w.set_velocity(id, Vec3::X * 2., Vec3::ZERO).unwrap();
        id
    };
    let cube = slide(-5., Vec3::ONE * 0.5);
    let tall = slide(5., Vec3::new(0.15, 1., 0.5));
    w.step().unwrap();
    let expected = 2. - 0.5 * 9.81 / 60.;
    assert!((w.velocity(cube).unwrap().x() - expected).abs() < 1e-5);
    assert_eq!(w.angular_velocity(cube).unwrap(), Vec3::ZERO);
    assert!(w.angular_velocity(tall).unwrap().z() < -0.001);
}

#[test]
fn cached_neighbours_neither_spend_capacity_nor_hide_incoming_boxes() {
    use sashiko_physics::{PhysicsCapacity, PhysicsConfig};
    let mut w = PhysicsWorld::prepare(PhysicsConfig {
        capacity: PhysicsCapacity {
            bodies: 3,
            contacts: 1,
            pairs: 1,
            joints: 0,
        },
        gravity: Vec3::ZERO,
        ..Default::default()
    })
    .unwrap();
    let a = insert(&mut w, Vec3::ZERO, true);
    for x in [-1.1, 1.1] {
        insert(&mut w, Vec3::X * x, true);
    }
    for _ in 0..90 {
        w.step().unwrap();
    }
    assert!(w.sleeping(a).unwrap());
    assert!(w.events().is_empty());
    w.impulse(a, Vec3::X * 12.).unwrap();
    w.step().unwrap();
    assert_eq!(w.events().len(), 1);
    assert_eq!(w.events()[0].change, ContactChange::Began);
    assert!(w.velocity(a).unwrap().x() < 11.);
    assert!(w.pose(a).unwrap().translation.x() > 0.);
}

#[test]
fn symmetric_columns_stay_in_plane_until_a_side_impulse() {
    // No rotation lock. Change the gravity axis to exercise all three
    // orientations of the contact section and the out-of-plane response.
    for (up, push, side) in [
        (Vec3::Y, Vec3::X, Vec3::Z),
        (Vec3::Z, Vec3::Y, Vec3::X),
        (-Vec3::X, Vec3::Z, Vec3::Y),
    ] {
        let mut w = PhysicsWorld::new(-up * 9.81, 1. / 60.);
        let half = Vec3::ONE * 32. - up * (31. * up.dot(Vec3::ONE));
        w.add_box(Pose3::from_translation(-up), half, BodyKind::Fixed)
            .unwrap();
        let column: Vec<_> = (0..8)
            .map(|i| insert(&mut w, up * (0.5 + i as f32), false))
            .collect();
        for _ in 0..240 {
            w.step().unwrap();
        }
        for (i, &id) in column.iter().enumerate() {
            assert!(w.sleeping(id).unwrap());
            assert!((w.pose(id).unwrap().translation.dot(up) - 0.5 - i as f32).abs() < 0.01);
        }
        let mut tipping = false;
        for _ in 0..85 {
            for &id in &column {
                w.impulse(id, push * 0.12).unwrap();
            }
            w.step().unwrap();
            for &id in &column {
                let spin = w.angular_velocity(id).unwrap();
                tipping |= spin.dot(side).abs() > 0.01;
                assert_eq!(w.pose(id).unwrap().translation.dot(side), 0.);
                assert_eq!(spin.cross(side), Vec3::ZERO);
            }
        }
        assert!(tipping);
        let top = column[7];
        let origin = w.pose(top).unwrap().translation;
        w.impulse_at(top, side * 2., origin + up * 0.25).unwrap();
        w.step().unwrap();
        assert!(w.pose(top).unwrap().translation.dot(side) > 0.001);
        assert!(w.angular_velocity(top).unwrap().dot(push).abs() > 0.01);
    }
}

#[test]
fn solving_columns_together_preserves_each_independent_trajectory() {
    check_columns(Vec3::Z);
    check_columns(Vec3::new(0.6, 0., 0.8));
}

fn check_columns(spin: Vec3) {
    let world = || {
        let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
        floor(&mut w);
        w
    };
    let column = |w: &mut PhysicsWorld, lane: usize| {
        let z = Vec3::Z * (lane as f32 * 6. - 12.);
        let ids = [0.5, 1.5, 2.5].map(|y| insert(w, z + Vec3::Y * y, false));
        // Vary friction and spin so convergence differs even though the
        // ordered contact graph and the initial spin axis are the same.
        let speed = [0.0001, 0.15, -0.4, 0.7, -1.][lane];
        w.set_material(
            ids[1],
            Material {
                friction: lane as f32 * 0.25,
                restitution: 0.,
            },
        )
        .unwrap();
        w.set_velocity(ids[2], Vec3::X * speed, spin * (-0.5 * speed))
            .unwrap();
        ids
    };
    let mut together = world();
    let mut separate: Vec<_> = (0..5)
        .map(|lane| {
            let mut w = world();
            let ids = column(&mut w, lane);
            (w, ids, column(&mut together, lane))
        })
        .collect();
    let sample = |w: &PhysicsWorld, id: BodyId| {
        let pose = w.pose(id).unwrap();
        let bits = |v: Vec3| v.to_array().map(f32::to_bits);
        (
            bits(pose.translation),
            <[f32; 4]>::from(pose.rotation).map(f32::to_bits),
            bits(w.velocity(id).unwrap()),
            bits(w.angular_velocity(id).unwrap()),
            w.sleeping(id).unwrap(),
        )
    };
    for tick in 0..100 {
        for (lane, (w, ids, group)) in separate.iter_mut().enumerate() {
            if tick == 45 && lane == 2 {
                // Break symmetry in just one column.
                w.impulse(ids[2], Vec3::Z).unwrap();
                together.impulse(group[2], Vec3::Z).unwrap();
            }
            w.step().unwrap();
        }
        together.step().unwrap();
        for (lane, (w, ids, group)) in separate.iter().enumerate() {
            for (&a, &b) in ids.iter().zip(group) {
                assert_eq!(
                    sample(w, a),
                    sample(&together, b),
                    "{spin:?}, tick {tick}, column {lane}"
                );
            }
        }
    }
}

#[test]
fn a_turning_corner_approaches_the_support_only_for_a_tipping_axis() {
    for axis in [Vec3::Y, Vec3::Z] {
        let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let ground = floor(&mut w);
        let id = insert(&mut w, Vec3::Y * 0.52, false);
        w.set_velocity(id, Vec3::ZERO, axis * 6.).unwrap();
        w.step().unwrap();
        let touching = w.events().iter().any(|event| {
            event.change == ContactChange::Began && event.pair == [id.key(), ground.key()]
        });
        if axis == Vec3::Y {
            assert!(!touching);
            assert_eq!(w.velocity(id).unwrap(), Vec3::ZERO);
        } else {
            assert!(touching);
            assert!(w.velocity(id).unwrap().y() > 0.);
            let corner = w
                .pose(id)
                .unwrap()
                .transform_point(Vec3::new(-0.5, -0.5, 0.5));
            assert!(corner.y() >= -0.001, "{corner:?}");
        }
    }
}

#[test]
fn collapsing_cuboids_stay_above_ground_and_come_to_rest() {
    let mut world = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    floor(&mut world);
    let mut boxes = Vec::new();
    for i in 0..128 {
        let center = Vec3::new(
            ((i % 8) as f32 - 3.5) * 1.35,
            0.5 + (i / 64) as f32,
            (((i / 8) % 8) as f32 - 3.5) * 1.35,
        );
        let half = Vec3::new(if i % 3 == 0 { 0.42 } else { 0.5 }, 0.5, 0.48);
        let id = world
            .add_box(
                Pose3::from_translation(center),
                half,
                BodyKind::Dynamic {
                    lock_rotation: false,
                },
            )
            .unwrap()
            .0;
        boxes.push((id, half));
    }
    for _ in 0..80 {
        world.step().unwrap();
    }
    assert!(boxes.iter().all(|&(id, _)| world.sleeping(id).unwrap()));
    // Kick adjacent stacks in opposing directions, off their centers of mass.
    // Test the lowest vertex, not just the body's center.
    let mut spinning = 0;
    let mut deepest = 0f32;
    let mut fell = false;
    for tick in 0..600 {
        if tick < 90 {
            for (i, &(id, _)) in boxes.iter().enumerate() {
                let x = if (i + i / 64) % 2 == 0 { 0.118 } else { -0.096 };
                let z = if (i / 8 + i / 64) % 2 == 0 {
                    0.09
                } else {
                    -0.072
                };
                let at = world.pose(id).unwrap().translation + Vec3::Y * 0.3;
                world.impulse_at(id, Vec3::new(x, 0., z), at).unwrap();
            }
        }
        world.step().unwrap();
        fell |= boxes[64..]
            .iter()
            .any(|&(id, _)| world.pose(id).unwrap().translation.y() < 0.7);
        let mut active = 0;
        for &(id, h) in &boxes {
            let p = world.pose(id).unwrap();
            let radius = |v| p.transform_vector(v).y().abs();
            let low = p.translation.y()
                - radius(Vec3::X * h.x())
                - radius(Vec3::Y * h.y())
                - radius(Vec3::Z * h.z());
            assert!(low.is_finite(), "tick {tick}");
            deepest = deepest.min(low);
            let spin = world.angular_velocity(id).unwrap();
            active += usize::from(spin.x().abs() > 0.01 && spin.z().abs() > 0.01);
        }
        spinning = spinning.max(active);
        if tick >= 90 && boxes.iter().all(|&(id, _)| world.sleeping(id).unwrap()) {
            break;
        }
    }
    assert!(spinning >= 32, "{spinning}");
    assert!(fell);
    assert!(deepest > -0.01, "{deepest}");
    assert!(boxes.iter().all(|&(id, _)| world.sleeping(id).unwrap()));
}

#[test]
fn a_redirected_box_stops_at_a_surface_outside_its_original_sweep() {
    for mesh in [false, true] {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        if mesh {
            mesh_floor(&mut world);
            for i in 0..10 {
                world
                    .add_box(
                        Pose3::from_translation(Vec3::X * (40. + i as f32 * 3.)),
                        Vec3::ONE,
                        BodyKind::Fixed,
                    )
                    .unwrap();
            }
        } else {
            floor(&mut world);
        }
        let lower = insert(&mut world, Vec3::Y * 0.52, false);
        let upper = insert(&mut world, Vec3::Y * 1.53, false);
        world
            .set_velocity(upper, -Vec3::Y * 18., Vec3::ZERO)
            .unwrap();
        // Exercise a whole-tick contact graph among freely spinning boxes.
        for i in 0..40 {
            let id = insert(&mut world, Vec3::new(i as f32 * 2., 5., 3.), false);
            world
                .set_velocity(id, Vec3::ZERO, Vec3::X + Vec3::Z)
                .unwrap();
        }
        world.step().unwrap();
        let bottom = world.pose(lower).unwrap().translation.y() - 0.5;
        assert!(
            (-0.00101..0.002).contains(&bottom),
            "mesh {mesh}, bottom {bottom}"
        );
        for _ in 0..15 {
            world.step().unwrap();
        }
        assert!(world.pose(lower).unwrap().translation.y() >= 0.498);
    }
}

#[test]
fn striking_a_sleeping_chain_wakes_the_whole_chain_and_preserves_momentum() {
    for spinning in [false, true] {
        let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        // Disconnected tumbling bodies select the whole-tick solver without
        // applying any external force to the chain.
        if spinning {
            for i in 0..40 {
                let id = insert(&mut w, Vec3::new(2. * i as f32, 5., 0.), false);
                w.set_velocity(id, Vec3::ZERO, Vec3::X + Vec3::Z).unwrap();
            }
        }
        let chain: Vec<_> = (0..32)
            .map(|i| insert(&mut w, Vec3::X * i as f32, false))
            .collect();
        let incoming = insert(&mut w, -Vec3::X * 3., false);
        for _ in 0..80 {
            w.step().unwrap();
        }
        assert!(chain.iter().all(|&id| w.sleeping(id).unwrap()));
        w.impulse(incoming, Vec3::X * 6.).unwrap();
        let mut hit = false;
        for _ in 0..50 {
            w.step().unwrap();
            // Unit boxes have unit mass. Treating even one of the sleeping
            // dynamic contacts as a fixed end loses the impact momentum.
            let mut momentum = w.velocity(incoming).unwrap();
            for &id in &chain {
                momentum += w.velocity(id).unwrap();
            }
            let error = momentum - Vec3::X * 6.;
            assert!(error.dot(error) < 1e-8, "{momentum:?}");
            if !hit && w.velocity(chain[0]).unwrap().x() > 0. {
                hit = true;
                assert!(chain.iter().all(|&id| !w.sleeping(id).unwrap()));
            }
        }
        assert!(hit);
    }
}

#[test]
fn velocity_overrides_are_atomic_and_preserve_independent_contacts() {
    use sashiko_physics::PhysicsError::{InvalidParameter, WrongWorld};

    fn scene() -> (PhysicsWorld, [BodyId; 5]) {
        let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
        floor(&mut w);
        let ids = [
            insert(&mut w, Vec3::Y * 0.5, false),
            insert(&mut w, Vec3::Y * 1.5, false),
            insert(&mut w, Vec3::new(-3., 0.5, 0.), true),
            insert(&mut w, Vec3::new(3., 0.5, 0.), true),
            insert(&mut w, Vec3::new(6., 0.5, 0.), false),
        ];
        w.add_distance_joint(ids[3], ids[4], 3.).unwrap();
        for _ in 0..120 {
            w.step().unwrap();
        }
        assert!(ids.iter().all(|&id| w.sleeping(id).unwrap()));
        (w, ids)
    }

    let (mut one, a) = scene();
    let (mut many, b) = scene();
    let before = many.state_hash();
    let valid = (b[0], Vec3::X, Vec3::Y);
    many.set_velocities(&[]).unwrap();
    for (invalid, error) in [
        ((a[2], Vec3::X, Vec3::ZERO), WrongWorld),
        ((b[2], Vec3::X, Vec3::Z), InvalidParameter),
        ((b[1], Vec3::X * f32::NAN, Vec3::ZERO), InvalidParameter),
    ] {
        assert_eq!(many.set_velocities(&[valid, invalid]), Err(error));
        assert_eq!(many.state_hash(), before);
    }
    let commands = |ids: [BodyId; 5]| {
        [
            (ids[0], Vec3::X, Vec3::Y),
            (ids[3], -Vec3::X, Vec3::ZERO),
            (ids[0], Vec3::Z, -Vec3::X),
        ]
    };
    many.set_velocities(&commands(b)).unwrap();
    for (id, v, spin) in commands(a) {
        one.set_velocity(id, v, spin).unwrap();
    }
    assert_eq!(many.state_hash(), one.state_hash());
    assert!(many.sleeping(b[2]).unwrap());
    assert!(!many.sleeping(b[1]).unwrap());
    assert!(!many.sleeping(b[4]).unwrap());
    for _ in 0..15 {
        many.step().unwrap();
        one.step().unwrap();
        assert_eq!(many.state_hash(), one.state_hash());
    }
    many.set_velocity(b[2], Vec3::X, Vec3::ZERO).unwrap();
    one.set_velocity(a[2], Vec3::X, Vec3::ZERO).unwrap();
    one.synchronize();
    // Drop the lower box with the edit index still populated. Its
    // removal changes contact indices and the new body reuses the slot.
    for (world, ids) in [(&mut many, b), (&mut one, a)] {
        world.remove_body(ids[0]).unwrap();
        let replacement = insert(world, Vec3::Y * 4., false);
        world
            .set_velocity(replacement, Vec3::Z, Vec3::ZERO)
            .unwrap();
        world.set_velocity(ids[4], Vec3::X, Vec3::ZERO).unwrap();
    }
    one.synchronize();
    assert_eq!(many.state_hash(), one.state_hash());
    for _ in 0..60 {
        many.step().unwrap();
        one.step().unwrap();
        assert_eq!(many.state_hash(), one.state_hash());
    }
}

#[test]
fn overriding_velocity_cancels_a_predicted_bounce() {
    for stop in [false, true] {
        let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        floor(&mut w);
        // The contact is predicted in the second half-step. Restitution
        // would be applied on the following tick.
        let id = insert(&mut w, Vec3::Y * 3.5, true);
        w.set_material(
            id,
            Material {
                friction: 0.,
                restitution: 0.75,
            },
        )
        .unwrap();
        w.set_velocity(id, -Vec3::Y * 240., Vec3::ZERO).unwrap();
        w.step().unwrap();
        assert!(w.velocity(id).unwrap().y() < 0.);
        if stop {
            w.set_velocity(id, Vec3::ZERO, Vec3::ZERO).unwrap();
        }
        w.step().unwrap();
        let expected = if stop { 0. } else { 180. };
        assert!((w.velocity(id).unwrap().y() - expected).abs() < 0.01);
    }
}
