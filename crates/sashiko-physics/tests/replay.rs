#[path = "../fixtures/replay.rs"]
mod fixture;

use sashiko_math::{Pose3, Vec3};
use sashiko_physics::{
    Bodies, BodyKind, ContactChange, Determinism, Limit, Material, PhysicsCapacity, PhysicsConfig,
    PhysicsError, PhysicsWorld, PreparedStaticMesh, RayQuery,
};

const DYNAMIC: BodyKind = BodyKind::Dynamic {
    lock_rotation: false,
};

#[test]
fn fixed_input_is_bit_exact_for_all_job_counts() {
    let expected = fixture::replay(None, |_| {});
    assert_eq!(fixture::digest(&expected), 0xcd68_0cf1_c842_a80f);
    #[cfg(not(target_arch = "wasm32"))]
    for count in [1, 2, 4] {
        let jobs = sashiko_jobs::JobSystem::new(count.try_into().unwrap()).unwrap();
        let actual = fixture::replay(Some(jobs.into()), |world| {
            let mut bytes = vec![0; world.snapshot_size()];
            world.write_snapshot(&mut bytes).unwrap();
            world.restore_bytes(&bytes, &[]).unwrap();
        });
        for (tick, (a, b)) in expected.iter().zip(actual).enumerate() {
            assert_eq!(*a, b, "{count} workers, tick {}", tick + 1);
        }
    }
}

fn simulation(capacity: PhysicsCapacity) -> PhysicsWorld {
    let mut world = PhysicsWorld::prepare(PhysicsConfig {
        capacity,
        ..Default::default()
    })
    .unwrap();
    world
        .add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(64., 1., 64.),
            BodyKind::Fixed,
        )
        .unwrap();
    world
        .add_box(
            Pose3::from_translation(Vec3::Y * 0.5),
            Vec3::ONE * 0.5,
            DYNAMIC,
        )
        .unwrap();
    world
}

#[test]
fn rollback_restores_contacts_joints_assets_and_recycled_slots() {
    let mut w = simulation(PhysicsCapacity::default());
    let first = w
        .ray(Vec3::Y * 3., -Vec3::Y * 4., Bodies::Dynamic)
        .unwrap()
        .collider
        .body();
    let second = w
        .add_box(
            Pose3::from_translation(Vec3::new(2., 0.5, 0.)),
            Vec3::ONE * 0.5,
            DYNAMIC,
        )
        .unwrap()
        .0;
    let joint = w.add_distance_joint(first, second, 2.).unwrap();
    let mesh = w
        .add_static_mesh(
            Pose3::IDENTITY,
            &[Vec3::Y * 4., Vec3::X * 10., Vec3::Z * 10.],
            &[[0, 1, 2]],
        )
        .unwrap()
        .0;
    w.set_translation(mesh, Vec3::X * 16.).unwrap();
    w.shift_origin(Vec3::Z * 3.).unwrap();
    let mut save = w.snapshot().unwrap();
    for _ in 0..120 {
        w.step().unwrap();
    }
    assert!(w.sleeping(first).unwrap());
    w.move_platform(mesh, Vec3::new(17., 0., -3.)).unwrap();
    let temp = w
        .add_box(Pose3::IDENTITY, Vec3::ONE, BodyKind::Fixed)
        .unwrap()
        .0;
    w.remove_body(temp).unwrap();
    save.capture(&w).unwrap();
    let size = w.snapshot_size();
    let mut bytes = vec![0xeb; size + 1];
    assert_eq!(
        w.write_snapshot(&mut bytes[..size - 1]),
        Err(PhysicsError::Capacity(Limit::Results))
    );
    assert!(bytes.iter().all(|x| *x == 0xeb));
    assert_eq!(w.write_snapshot(&mut bytes), Ok(size));
    assert_eq!(bytes.pop(), Some(0xeb));
    let at_save = w.state_hash();
    let resume = |w: &mut PhysicsWorld| {
        let id = w.body_id(first.key()).unwrap();
        let other = w.body_id(second.key()).unwrap();
        let link = w.joint_id(joint.key()).unwrap();
        w.impulse_at(id, Vec3::new(0.5, 2., 0.), Vec3::new(0., 1., -3.))
            .unwrap();
        std::array::from_fn::<_, 100, _>(|tick| {
            if tick == 20 {
                w.remove_joint(link).unwrap();
                w.remove_body(other).unwrap();
                let replacement = w
                    .add_box(
                        Pose3::from_translation(Vec3::Y * 2.),
                        Vec3::ONE * 0.5,
                        DYNAMIC,
                    )
                    .unwrap()
                    .0;
                assert_ne!(replacement.key(), other.key());
                assert_eq!(w.impulse(other, Vec3::X), Err(PhysicsError::WrongWorld));
            }
            w.step().unwrap();
            w.state_hash()
        })
    };
    let expected = resume(&mut w);
    w.remove_body(mesh).unwrap();
    assert_eq!(save.capture(&w), Err(PhysicsError::IncompatibleSnapshot));
    assert_eq!(save.tick(), 120);
    w.restore(&save).unwrap();
    assert_eq!(w.remove_joint(joint), Err(PhysicsError::WrongWorld));
    assert_eq!(w.pose(first), Err(PhysicsError::WrongWorld));
    assert_eq!(w.state_hash(), at_save);
    assert_eq!(resume(&mut w), expected);
    let mut fresh = PhysicsWorld::prepare(w.config()).unwrap();
    fresh.restore(&save).unwrap();
    assert_eq!(fresh.state_hash(), at_save);
    assert_eq!(resume(&mut fresh), expected);
    let mut incompatible = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let hash = incompatible.state_hash();
    assert_eq!(
        incompatible.restore(&save),
        Err(PhysicsError::IncompatibleSnapshot)
    );
    assert_eq!(incompatible.state_hash(), hash);

    // Transfer to another world with separately prepared mesh storage.
    let asset = |scale| {
        PreparedStaticMesh::new(
            Pose3::IDENTITY,
            &[Vec3::Y * scale, Vec3::X * 10., Vec3::Z * 10.],
            &[[0, 1, 2]],
        )
        .unwrap()
    };
    let assets = [asset(4.)];
    let reject = Err(PhysicsError::IncompatibleSnapshot);
    assert_eq!(incompatible.restore_bytes(&bytes, &assets), reject);
    assert_eq!(incompatible.state_hash(), hash);
    let mut small = PhysicsWorld::prepare(PhysicsConfig {
        capacity: PhysicsCapacity {
            bodies: 4,
            ..Default::default()
        },
        ..w.config()
    })
    .unwrap();
    assert_eq!(
        small.restore_bytes(&bytes, &assets),
        Err(PhysicsError::Capacity(Limit::Bodies))
    );
    let prior = fresh.state_hash();
    let old_id = fresh.body_id(first.key()).unwrap();
    assert_eq!(fresh.restore_bytes(&bytes, &[]), reject);
    assert_eq!(fresh.restore_bytes(&bytes, &[asset(3.)]), reject);
    assert_eq!(fresh.restore_bytes(&bytes[..size - 1], &assets), reject);
    bytes[size / 2] ^= 1;
    assert_eq!(fresh.restore_bytes(&bytes, &assets), reject);
    bytes[size / 2] ^= 1;
    assert_eq!(fresh.state_hash(), prior);
    assert!(fresh.pose(old_id).is_ok());
    fresh.restore_bytes(&bytes, &assets).unwrap();
    assert_eq!(fresh.pose(old_id), Err(PhysicsError::WrongWorld));
    assert_eq!(
        fresh.body_by_serial(first.key().serial()).unwrap().key(),
        first.key()
    );
    assert_eq!(
        fresh.joint_by_serial(joint.key().serial()).unwrap().key(),
        joint.key()
    );
    assert_eq!(fresh.state_hash(), at_save);
    assert_eq!(resume(&mut fresh), expected);
}

#[test]
fn exhausted_storage_never_partially_publishes_or_consumes_an_impulse() {
    let full = PhysicsCapacity {
        bodies: 2,
        pairs: 1,
        contacts: 1,
        joints: 0,
    };
    let mut reference = simulation(full);
    let apply = |w: &mut PhysicsWorld| {
        let id = w
            .ray(Vec3::Y * 2., -Vec3::Y * 3., Bodies::Dynamic)
            .unwrap()
            .collider
            .body();
        w.impulse(id, Vec3::X).unwrap();
        id
    };
    apply(&mut reference);
    reference.step().unwrap();
    for (limit, cap) in [
        (Limit::Pairs, PhysicsCapacity { pairs: 0, ..full }),
        (
            Limit::Contacts,
            PhysicsCapacity {
                contacts: 0,
                ..full
            },
        ),
    ] {
        let mut w = simulation(cap);
        let id = apply(&mut w);
        let hash = w.state_hash();
        assert_eq!(
            w.add_box(Pose3::IDENTITY, Vec3::ONE, DYNAMIC),
            Err(PhysicsError::Capacity(Limit::Bodies))
        );
        assert_eq!(w.step(), Err(PhysicsError::Capacity(limit)));
        assert_eq!(w.tick(), 0);
        assert_eq!(w.state_hash(), hash);
        assert_eq!(
            w.reserve(PhysicsCapacity {
                bodies: usize::MAX,
                ..full
            }),
            Err(PhysicsError::Allocation)
        );
        w.reserve(full).unwrap();
        assert_eq!(w.velocity(id), Ok(Vec3::X));
        w.step().unwrap();
        assert_eq!(w.state_hash(), reference.state_hash());
        let q = RayQuery {
            origin: Vec3::Y * 3.,
            delta: -Vec3::Y * 6.,
            bodies: Bodies::All,
        };
        let mut out = [None];
        assert_eq!(
            w.rays(&[q, q], &mut out),
            Err(PhysicsError::Capacity(Limit::Results))
        );
        assert_eq!(out, [None]);
    }
}

#[test]
fn retirement_preserves_an_end_event_across_a_portable_checkpoint() {
    let mut w = simulation(PhysicsCapacity::default());
    w.step().unwrap();
    let old = w.events()[0];
    assert_eq!(old.change, ContactChange::Began);
    let old_id = w.body_id(old.pair[0]).unwrap();
    w.remove_body(old_id).unwrap();
    let replacement = w
        .add_box(
            Pose3::from_translation(Vec3::Y * 0.5),
            Vec3::ONE * 0.5,
            DYNAMIC,
        )
        .unwrap()
        .0;
    let mut bytes = vec![0; w.snapshot_size()];
    w.write_snapshot(&mut bytes).unwrap();
    w.step().unwrap();
    let expected = w.state_hash();
    w.restore_bytes(&bytes, &[]).unwrap();
    assert_eq!(w.events(), &[old]);
    assert!(w.body_id(old.pair[0]).is_none());
    w.step().unwrap();
    assert_eq!(w.state_hash(), expected);
    assert_eq!(w.events()[0].change, ContactChange::Ended);
    assert_eq!(w.events()[0].pair, old.pair);
    assert_eq!(w.events()[1].change, ContactChange::Began);
    assert_eq!(w.events()[1].pair[0], replacement.key());
}

#[test]
fn failed_integration_does_not_publish_movement_or_replace_events() {
    let mut w = simulation(PhysicsCapacity::default());
    w.step().unwrap();
    let id = w.body_id(w.events()[0].pair[0]).unwrap();
    w.set_velocity(id, Vec3::Y, Vec3::X * f32::MAX).unwrap();
    let hash = w.state_hash();
    assert_eq!(w.step(), Err(PhysicsError::NumericalFailure));
    assert_eq!(w.state_hash(), hash);
    assert_eq!(w.tick(), 1);
    w.set_velocity(id, Vec3::Y, Vec3::ZERO).unwrap();
    w.step().unwrap();
    assert_eq!(w.tick(), 2);
}

#[test]
fn bounce_can_begin_and_end_within_a_single_tick() {
    let mut w = simulation(PhysicsCapacity::default());
    let id = w
        .ray(Vec3::Y * 3., -Vec3::Y * 4., Bodies::Dynamic)
        .unwrap()
        .collider
        .body();
    w.set_material(
        id,
        Material {
            friction: 0.,
            restitution: 1.,
        },
    )
    .unwrap();
    w.impulse(id, -Vec3::Y * 2.).unwrap();
    w.step().unwrap();
    assert_eq!(w.events().len(), 2);
    assert_eq!(w.events()[0].change, ContactChange::Began);
    assert_eq!(w.events()[1].change, ContactChange::Ended);
    assert_eq!(w.events()[0].pair, w.events()[1].pair);
    w.step().unwrap();
    assert!(w.events().is_empty());
}

#[test]
fn incompatible_rules_and_invalid_inputs_are_rejected_at_the_boundary() {
    for dt in [0., f32::from_bits(1), -1., f32::INFINITY, f32::NAN] {
        assert!(matches!(
            PhysicsWorld::prepare(PhysicsConfig {
                timestep: dt,
                ..Default::default()
            }),
            Err(PhysicsError::InvalidParameter)
        ));
    }
    assert!(matches!(
        PhysicsWorld::prepare(PhysicsConfig {
            determinism: Determinism::CrossBackend,
            ..Default::default()
        }),
        Err(PhysicsError::UnsupportedExecution)
    ));
    let mut w = simulation(PhysicsCapacity::default());
    let id = w
        .ray(Vec3::Y * 2., -Vec3::Y * 3., Bodies::Dynamic)
        .unwrap()
        .collider
        .body();
    let hash = w.state_hash();
    assert_eq!(
        w.add_box(Pose3::IDENTITY, Vec3::ZERO, DYNAMIC),
        Err(PhysicsError::InvalidGeometry)
    );
    assert_eq!(
        w.set_translation(id, Vec3::Y * f32::NAN),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        w.impulse(id, Vec3::Y * f32::INFINITY),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        w.set_material(
            id,
            Material {
                friction: 1.,
                restitution: 1.1
            }
        ),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(w.state_hash(), hash);
}
