use sashiko_math::{Aabb3, Pose3, Rotation3, Vec3};
use sashiko_physics::{Bodies, BodyKind, CapsuleMotor, PhysicsWorld};

fn wall(w: &mut PhysicsWorld, c: Vec3, h: Vec3) -> sashiko_physics::BodyId {
    w.add_box(Pose3::from_translation(c), h, BodyKind::Fixed)
        .unwrap()
        .0
}

fn motor() -> CapsuleMotor {
    CapsuleMotor::new(0.3, 1.8, 0.25, 0.8, 0.2).unwrap()
}

#[test]
fn a_ledge_does_not_lend_support_to_the_air_and_replacement_invalidates_hits() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let id = wall(&mut w, -Vec3::Y, Vec3::ONE);
    w.synchronize();
    let feet = Vec3::new(0.95, 0.006, 0.);
    let m = motor();
    let takeoff = m.resolve(&w, feet, Vec3::new(0.5, -0.02, 0.), Bodies::Fixed);
    assert!(takeoff.ground.is_none());
    let air = m.resolve(&w, feet + takeoff.translation, -Vec3::Y * 0.3, Bodies::All);
    assert!(air.ground.is_none() && air.translation.y() < -0.29);
    w.remove_body(id).unwrap();
    let next = wall(&mut w, -Vec3::Y, Vec3::ONE);
    for _ in 0..2 {
        assert_eq!(
            m.resolve(&w, feet, -Vec3::Y * 0.01, Bodies::All)
                .ground
                .unwrap()
                .collider,
            next.collider()
        );
        w.synchronize();
    }
    assert_ne!(id, next);
    w.set_translation(next, Vec3::new(0.1, -1., 0.)).unwrap();
    let ride = m.resolve(&w, feet, Vec3::new(0.1, -0.02, 0.), Bodies::All);
    assert!((ride.translation.x() - 0.1).abs() < 0.0001);
    assert_eq!(ride.ground.unwrap().collider, next.collider());
}

#[test]
fn low_headroom_blocks_a_step_and_diagonal_motion_slides_along_the_wall() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    wall(&mut w, -Vec3::Y, Vec3::new(4., 1., 4.));
    wall(&mut w, Vec3::new(2., 0.1, 0.), Vec3::new(1.5, 0.1, 4.));
    let roof = wall(&mut w, Vec3::new(0., 2.9, 0.), Vec3::new(4., 1., 4.));
    w.synchronize();
    let m = motor();
    let mut p = Vec3::Y * 0.006;
    for _ in 0..30 {
        p += m
            .resolve(&w, p, Vec3::new(0.05, -0.02, 0.), Bodies::All)
            .translation;
    }
    assert!(p.x() < 0.3 && p.y() < 0.1, "{p:?}");
    let jump = m.resolve(&w, p, Vec3::Y, Bodies::All);
    assert!(jump.hit_ceiling && jump.ground.is_none() && jump.translation.y() < 0.1);
    w.remove_body(roof).unwrap();
    wall(&mut w, Vec3::new(2., 2., 0.), Vec3::new(0.05, 2., 4.));
    for _ in 0..60 {
        let step = m.resolve(&w, p, Vec3::new(0.05, -0.02, 0.03), Bodies::All);
        assert!(step.ground.is_some(), "{p:?} {step:?}");
        p += step.translation;
    }
    assert!((1.63..1.65).contains(&p.x()) && p.z() > 1.7, "{p:?}");
}

#[test]
fn steep_incline_slides_but_horizontal_motion_cannot_climb_it() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let q = Rotation3::from_axis_angle(Vec3::Z, 1.1).unwrap();
    w.add_box(
        Pose3::new(Vec3::ZERO, q),
        Vec3::new(10., 0.1, 4.),
        BodyKind::Fixed,
    )
    .unwrap();
    let m = motor();
    let fall = m.resolve(&w, Vec3::Y * 2., -Vec3::Y * 2., Bodies::All);
    assert!(
        fall.sliding && fall.ground.is_none() && fall.translation.x() < -0.1,
        "{fall:?}"
    );
    let climb = m.resolve(
        &w,
        Vec3::Y * 2. + fall.translation,
        Vec3::X * 0.5,
        Bodies::All,
    );
    assert!(climb.translation.y() < 0.001 && climb.ground.is_none());
}

#[test]
fn rounded_corner_and_oriented_face_have_surface_witnesses() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let first = wall(&mut w, Vec3::ZERO, Vec3::ONE);
    wall(&mut w, Vec3::ZERO, Vec3::ONE);
    w.synchronize();
    let hit = w
        .sweep_ball(Vec3::new(-3., 1.3, 0.), 0.5, Vec3::X * 4., Bodies::All)
        .unwrap();
    assert_eq!(hit.collider, first.collider());
    assert!((hit.fraction - 0.4).abs() < 1.0e-5);
    assert!((hit.point - Vec3::new(-1., 1., 0.)).length() < 1.0e-5);
    assert!((hit.normal - Vec3::new(-0.8, 0.6, 0.)).length() < 1.0e-5);
    assert!(
        w.sweep_ball(Vec3::new(-3., 1.51, 0.), 0.5, Vec3::X * 4., Bodies::All)
            .is_none()
    );
    let q = Rotation3::from_axis_angle(Vec3::Z, 0.57).unwrap();
    let c = Vec3::new(8., 0., 0.);
    w.add_box(Pose3::new(c, q), Vec3::new(2., 0.2, 3.), BodyKind::Fixed)
        .unwrap();
    let a = Aabb3::from_center_half_extents(c + Vec3::Y * 3., Vec3::ONE * 0.5);
    let delta = -Vec3::Y * 5.;
    let hit = w.sweep_box(a, delta, Bodies::All).unwrap();
    let face = q.rotate_vector(Vec3::Y);
    assert!(
        (hit.point - c).dot(face) > 0.1999 && (hit.point - c).dot(face) < 0.2001,
        "{hit:?}"
    );
    let local = hit.point - (a.center() + delta * hit.fraction);
    assert!(local.to_array().iter().all(|v| v.abs() < 0.5001));
    assert!(hit.normal.dot(face) > 0.999);
}

#[test]
fn indexed_queries_match_exhaustive_boxes_with_moving_and_recycled_leaves() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let mut seed = 278844u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    let mut point = || Vec3::new(next() * 20. - 10., next() * 8. - 4., next() * 20. - 10.);
    let mut boxes: Vec<_> = (0..128)
        .map(|_| {
            let p = point();
            (wall(&mut w, p, Vec3::ONE * 0.5), p)
        })
        .collect();
    for turn in 0..3 {
        if turn != 0 {
            for (i, (id, c)) in boxes.iter_mut().enumerate().step_by(3) {
                *c = point();
                if i % 2 == 0 {
                    w.remove_body(*id).unwrap();
                    *id = wall(&mut w, *c, Vec3::ONE * 0.5);
                } else {
                    w.set_translation(*id, *c).unwrap();
                }
            }
        }
        w.synchronize();
        for _ in 0..300 {
            let p = point();
            let delta = point() - p;
            let a = Aabb3::from_center_half_extents(p, Vec3::ONE * 0.3);
            let mut fraction: f32 = 2.;
            let mut overlaps = false;
            for &(_, c) in &boxes {
                overlaps |= (p - c).to_array().iter().all(|x| x.abs() <= 0.8);
                let mut t0: f32 = 0.;
                let mut t1: f32 = 1.;
                for j in 0..3 {
                    let x = (c[j] - 0.5 - p[j]) / delta[j];
                    let y = (c[j] + 0.5 - p[j]) / delta[j];
                    t0 = t0.max(x.min(y));
                    t1 = t1.min(x.max(y));
                }
                if t0 <= t1 {
                    fraction = fraction.min(t0);
                }
            }
            assert_eq!(overlaps, w.overlaps_box(a, Bodies::All));
            let got = w.ray(p, delta, Bodies::All).map_or(2., |h| h.fraction);
            assert!((got - fraction).abs() < 1.0e-5, "{got} != {fraction}");
        }
    }
}

#[test]
fn long_oblique_mesh_picks_preserve_seams_and_endpoints() {
    let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let corners = [
        Vec3::new(-16., 0., -16.),
        Vec3::new(-16., 0., 16.),
        Vec3::new(16., 0., 16.),
        Vec3::new(16., 0., -16.),
    ];
    let (_, floor) = world
        .add_static_mesh(Pose3::IDENTITY, &corners, &[[0, 1, 2], [2, 3, 0]])
        .unwrap();
    world.synchronize();
    for x in [-16., -0.25, 0., 16.] {
        for v in [
            Vec3::new(256., -1., 128.),
            Vec3::new(-64., 3., 0.),
            Vec3::new(0., -12., -128.),
        ] {
            let p = Vec3::new(x, 0., x);
            for scale in [1., 2.] {
                let hit = world.ray(p - v, v * scale, Bodies::Fixed).unwrap();
                assert_eq!(hit.collider, floor);
                assert_eq!(hit.point, p);
                assert_eq!(hit.fraction, 1. / scale);
            }
        }
    }
}

#[test]
fn ray_at_a_shared_edge_keeps_hit_order_when_the_floor_moves() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let tile = wall(&mut w, -Vec3::Y, Vec3::ONE);
    for i in 1..32 {
        wall(&mut w, Vec3::new(-2. * i as f32, -1., 0.), Vec3::ONE);
    }
    let floor = wall(&mut w, -Vec3::Y, Vec3::new(64., 1., 64.));
    let cast = |w: &PhysicsWorld, x| {
        w.ray(Vec3::new(x, 1., 0.), -Vec3::Y, Bodies::Fixed)
            .map(|hit| hit.collider)
    };
    // End exactly on both top faces. The earlier key wins, even if the
    // large floor is visited first by the spatial index.
    assert_eq!(cast(&w, 1.), Some(tile.collider()));
    w.synchronize();
    assert_eq!(cast(&w, 1.), Some(tile.collider()));
    assert_eq!(cast(&w, 1_f32.next_up()), Some(floor.collider()));

    w.move_platform(floor, Vec3::new(256., -1., 0.)).unwrap();
    assert_eq!(cast(&w, 2.), Some(floor.collider()));
    assert_eq!(cast(&w, 256.), None);
    w.step().unwrap();
    assert_eq!(cast(&w, 1.), Some(tile.collider()));
    assert_eq!(cast(&w, 2.), None);
    assert_eq!(cast(&w, 256.), Some(floor.collider()));
}

#[test]
fn box_and_mesh_casts_agree_before_and_after_sync_when_a_slot_is_reused() {
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let tile = |w: &mut PhysicsWorld| {
        w.add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::ONE,
            BodyKind::Dynamic {
                lock_rotation: false,
            },
        )
        .unwrap()
        .0
    };
    let first = tile(&mut w);
    let corners = [
        Vec3::new(-16., 0., -16.),
        Vec3::new(-16., 0., 16.),
        Vec3::new(16., 0., 16.),
        Vec3::new(16., 0., -16.),
    ];
    let (_, floor) = w
        .add_static_mesh(
            Pose3::from_translation(Vec3::ZERO),
            &corners,
            &[[0, 1, 2], [2, 3, 0]],
        )
        .unwrap();
    let casts = |w: &PhysicsWorld| {
        let p = Vec3::new(0.5, 1., 0.);
        let d = -Vec3::Y * 2.;
        let a = Aabb3::from_center_half_extents(p, Vec3::ONE * 0.125);
        [Bodies::All, Bodies::Dynamic, Bodies::Fixed].map(|b| {
            [
                w.ray(p, d, b).unwrap(),
                w.sweep_ball(p, 0.125, d, b).unwrap(),
                w.sweep_box(a, d, b).unwrap(),
            ]
        })
    };
    // The tile and mesh have the same top face. Visiting the larger
    // mesh first must not change any witness or the tie breaker.
    let before = casts(&w);
    assert_eq!(before[0], before[1]);
    assert!(before[0].iter().all(|h| h.collider == first.collider()));
    w.synchronize();
    assert_eq!(casts(&w), before);

    // Reusing the tile's slot assigns it a later key than the mesh.
    w.remove_body(first).unwrap();
    let next = tile(&mut w);
    let after = casts(&w);
    assert_eq!(after[0], after[2]);
    assert!(after[0].iter().all(|h| h.collider == floor));
    assert!(after[1].iter().all(|h| h.collider == next.collider()));
    w.synchronize();
    assert_eq!(casts(&w), after);
}
