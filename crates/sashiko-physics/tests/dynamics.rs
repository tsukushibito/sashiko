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

#[test]
fn box_settles_across_a_triangle_seam() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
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
    let b = insert(&mut w, Vec3::Y * 2., false);
    for _ in 0..240 {
        w.step().unwrap();
    }
    assert!((w.pose(b).unwrap().translation - Vec3::Y * 0.5).length() < 0.01);
    assert!(w.sleeping(b).unwrap());
}
