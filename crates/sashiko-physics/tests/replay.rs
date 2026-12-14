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
    assert_eq!(fixture::digest(&expected), 0x09b9_44ba_3da2_f50e);
    #[cfg(not(target_arch = "wasm32"))]
    for count in [1, 2, 4, 8, 9] {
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

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn packed_islands_match_a_fresh_world_across_contact_loss_sleep_and_reuse() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    w.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    let floor = w
        .add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(96., 1., 96.),
            BodyKind::Fixed,
        )
        .unwrap()
        .0;
    // Interleaved slot order forces the solver to gather disjoint
    // components even though every stack rests on the same support.
    let mut boxes = Vec::new();
    for row in [0., 1.] {
        for i in 0..40 {
            let p = Vec3::new(3. * (i as f32 - 20.), 0.5 + row, 0.);
            boxes.push(
                w.add_box(Pose3::from_translation(p), Vec3::ONE * 0.5, DYNAMIC)
                    .unwrap()
                    .0,
            );
        }
    }
    let mut reference = PhysicsWorld::prepare(w.config()).unwrap();
    let mut bytes = vec![0; 256 * 1024];
    let mut link = None;
    for tick in 0..190 {
        match tick {
            65 => assert!(boxes.iter().all(|&id| w.sleeping(id).unwrap())),
            70..=85 => {
                // Switch from stacks alone to a mixture that includes a
                // box whose pressure can be solved in closed form.
                if tick == 74 {
                    boxes.push(
                        w.add_box(
                            Pose3::from_translation(Vec3::new(0., 0.5, 4.)),
                            Vec3::ONE * 0.5,
                            DYNAMIC,
                        )
                        .unwrap()
                        .0,
                    );
                }
                for &id in &boxes {
                    w.impulse(id, Vec3::X * 0.12).unwrap();
                }
            }
            86 => w.impulse(boxes[49], Vec3::Y * 3.).unwrap(),
            97 => w.move_platform(floor, Vec3::new(0., -0.98, 0.)).unwrap(),
            99 => w.shift_origin(Vec3::Z * 12.).unwrap(),
            106 => link = Some(w.add_distance_joint(boxes[1], boxes[2], 2.8).unwrap()),
            114 => w.remove_joint(link.take().unwrap()).unwrap(),
            121 => {
                let pose = w.pose(boxes[6]).unwrap();
                w.remove_body(boxes[6]).unwrap();
                boxes[6] = w.add_box(pose, Vec3::ONE * 0.5, DYNAMIC).unwrap().0;
                w.synchronize();
            }
            _ => {}
        }
        let len = w.write_snapshot(&mut bytes).unwrap();
        reference.restore_bytes(&bytes[..len], &[]).unwrap();
        reference.step().unwrap();
        w.step().unwrap();
        assert_eq!(reference.state_hash(), w.state_hash(), "tick {tick}");
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn partially_awake_contacts_match_uncached_steps_and_queries() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    w.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    let floor = w
        .add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(32., 1., 32.),
            BodyKind::Fixed,
        )
        .unwrap()
        .0;
    let boxes: Vec<_> = (0..128)
        .map(|i| {
            let p = Vec3::new(
                (i % 16) as f32 * 1.3 - 9.75,
                0.5,
                (i / 16) as f32 * 3. - 10.5,
            );
            w.add_box(
                Pose3::from_translation(p),
                Vec3::ONE * 0.5,
                BodyKind::Dynamic {
                    lock_rotation: i % 2 == 0,
                },
            )
            .unwrap()
            .0
        })
        .collect();
    let mut reference = PhysicsWorld::prepare(w.config()).unwrap();
    let mut bytes = vec![0; 256 * 1024];
    for tick in 0..170 {
        match tick {
            64 => assert!(boxes.iter().all(|&id| w.sleeping(id).unwrap())),
            68..=97 => {
                // Neighbouring envelopes overlap even before any boxes
                // meet. One leaves the floor while the rest slide past it.
                if tick == 72 {
                    w.impulse(boxes[79], Vec3::Y * 3.).unwrap();
                }
                if tick == 88 {
                    w.impulse(boxes[1], Vec3::X * 8.).unwrap();
                }
                for &id in &boxes[0..80] {
                    w.impulse(id, Vec3::X * 0.12).unwrap();
                }
            }
            98 => w.impulse(boxes[95], Vec3::Y * 2.).unwrap(),
            100 => w
                .set_material(
                    boxes[0],
                    Material {
                        friction: 0.2,
                        restitution: 0.,
                    },
                )
                .unwrap(),
            117 => w.move_platform(floor, Vec3::new(0.1, -1., 0.)).unwrap(),
            120 => w.shift_origin(Vec3::X * 3.).unwrap(),
            132 => w.set_translation(boxes[1], Vec3::Y * 4.).unwrap(),
            _ => {}
        }
        let len = w.write_snapshot(&mut bytes).unwrap();
        reference.restore_bytes(&bytes[..len], &[]).unwrap();
        reference.step().unwrap();
        w.step().unwrap();
        assert_eq!(reference.state_hash(), w.state_hash(), "tick {tick}");
        let ray = |world: &PhysicsWorld| {
            let origin = w.pose(boxes[0]).unwrap().translation + Vec3::Y * 3.;
            let h = world.ray(origin, -Vec3::Y * 6., Bodies::Dynamic).unwrap();
            (h.collider.body().key(), h.fraction, h.normal)
        };
        assert_eq!(ray(&w), ray(&reference));
    }
}

#[test]
fn leaving_an_isolated_pair_can_exhaust_capacity_without_publishing() {
    let small = PhysicsCapacity {
        bodies: 3,
        pairs: 2,
        contacts: 2,
        joints: 0,
    };
    let full = PhysicsCapacity {
        pairs: 3,
        contacts: 3,
        ..small
    };
    let mut world = simulation(small);
    let moving = world
        .add_box(
            Pose3::from_translation(Vec3::new(-3., 0.5, 0.)),
            Vec3::ONE * 0.5,
            DYNAMIC,
        )
        .unwrap()
        .0;
    for _ in 0..8 {
        world.step().unwrap();
    }
    world.impulse(moving, Vec3::X * 300.).unwrap();
    let before = world.state_hash();
    let mut reference = PhysicsWorld::prepare(PhysicsConfig {
        capacity: full,
        ..world.config()
    })
    .unwrap();
    reference.restore(&world.snapshot().unwrap()).unwrap();
    reference.step().unwrap();
    assert_eq!(world.step(), Err(PhysicsError::Capacity(Limit::Pairs)));
    assert_eq!(before, world.state_hash());
    world.reserve(full).unwrap();
    world.step().unwrap();
    assert_eq!(world.state_hash(), reference.state_hash());
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn connected_grid_matches_serial_steps_with_uneven_pair_counts() {
    let config = PhysicsConfig {
        capacity: PhysicsCapacity {
            bodies: 513,
            pairs: 1650,
            contacts: 1650,
            joints: 0,
        },
        ..Default::default()
    };
    let mut reference = PhysicsWorld::prepare(config).unwrap();
    let mut w = PhysicsWorld::prepare(config).unwrap();
    w.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    // Concentrate the contacts in the first half of the body slots.
    // The complete list fits, even though a range can exceed its share.
    let create = |w: &mut PhysicsWorld| {
        w.add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(64., 1., 64.),
            BodyKind::Fixed,
        )
        .unwrap();
        (0..512)
            .map(|i| {
                let x = (i % 16) as f32;
                let z = ((i / 16) % 16) as f32;
                let p = if i < 256 {
                    Vec3::new(x, 0.5, z)
                } else {
                    Vec3::new(2. * x - 31., 0.5, 2. * z - 33.)
                };
                w.add_box(
                    Pose3::from_translation(p),
                    Vec3::ONE * 0.5,
                    BodyKind::Dynamic {
                        lock_rotation: true,
                    },
                )
                .unwrap()
                .0
            })
            .collect::<Vec<_>>()
    };
    let serial = create(&mut reference);
    let shared = create(&mut w);
    let advance = |w: &mut PhysicsWorld, ids: &[sashiko_physics::BodyId], tick: usize| {
        for &id in ids {
            w.impulse(id, Vec3::X * 0.12).unwrap();
        }
        if tick == 9 {
            w.impulse(ids[0], Vec3::X * 2.).unwrap();
        }
        if tick == 13 {
            w.impulse(ids[72], Vec3::Y * 2.).unwrap();
        }
        w.step().unwrap();
    };
    for tick in 0..18 {
        advance(&mut reference, &serial, tick);
        advance(&mut w, &shared, tick);
        assert_eq!(reference.state_hash(), w.state_hash(), "tick {tick}");
    }
    assert!(w.pose(shared[72]).unwrap().translation.y() > 0.55);
}

#[test]
fn a_sliding_box_finds_a_sleeping_neighbour_after_several_bounds_updates() {
    // Only one of the eight boxes moves. Its new neighbour has a
    // smaller key. The floor already uses every candidate slot.
    let small = PhysicsCapacity {
        bodies: 9,
        pairs: 8,
        contacts: 8,
        joints: 0,
    };
    let full = PhysicsCapacity {
        pairs: 9,
        contacts: 9,
        ..small
    };
    let mut w = simulation(small);
    for i in 1..=6 {
        w.add_box(
            Pose3::from_translation(Vec3::new(0., 0.5, 3. * i as f32)),
            Vec3::ONE * 0.5,
            DYNAMIC,
        )
        .unwrap();
    }
    let moving = w
        .add_box(
            Pose3::from_translation(Vec3::new(-4., 0.5, 0.)),
            Vec3::ONE * 0.5,
            DYNAMIC,
        )
        .unwrap()
        .0;
    for _ in 0..100 {
        w.step().unwrap();
    }
    assert!(w.sleeping(moving).unwrap());
    let mut reference = PhysicsWorld::prepare(PhysicsConfig {
        capacity: full,
        ..w.config()
    })
    .unwrap();
    w.impulse(moving, Vec3::X * 6.).unwrap();
    for tick in 0..90 {
        reference.restore(&w.snapshot().unwrap()).unwrap();
        reference.step().unwrap();
        let before = w.state_hash();
        match w.step() {
            Ok(()) => assert_eq!(w.state_hash(), reference.state_hash(), "tick {tick}"),
            Err(PhysicsError::Capacity(Limit::Pairs)) => {
                assert!(tick > 15);
                assert_eq!(w.state_hash(), before);
                w.reserve(full).unwrap();
                w.step().unwrap();
                assert_eq!(w.state_hash(), reference.state_hash());
                assert!(w.events().iter().any(|e|e.change==ContactChange::Began && e.pair.contains(&moving.key())));
                return;
            }
            Err(error) => panic!("{error:?}"),
        }
    }
    panic!("the slide never reached the other box");
}

#[test]
fn many_rotating_contacts_use_only_actual_manifold_capacity() {
    // Parallel narrow phase can write directly when the contacts buffer
    // fits every candidate. These angled, separated boxes have overlapping
    // bounds, so the tighter buffer must compact actual hits first.
    let capacity = |contacts| PhysicsCapacity {
        bodies: 129,
        pairs: 1024,
        contacts,
        joints: 0,
    };
    let make = |contacts| {
        let mut w = PhysicsWorld::prepare(PhysicsConfig {
            capacity: capacity(contacts),
            ..Default::default()
        })
        .unwrap();
        w.add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(32., 1., 32.),
            BodyKind::Fixed,
        )
        .unwrap();
        let rotation = sashiko_math::Rotation3::from_unnormalized([0., 0.4, 0., 1.]).unwrap();
        for i in 0..128 {
            let p = Vec3::new((i % 16) as f32 - 7.5, 0.5, (i / 16) as f32 * 3. - 10.);
            let (id, _) = w
                .add_box(Pose3::new(p, rotation), Vec3::new(0.75, 0.5, 0.14), DYNAMIC)
                .unwrap();
            w.set_velocity(id, Vec3::ZERO, Vec3::new(0.2, 0.12, -0.08))
                .unwrap();
        }
        w
    };
    let mut tight = make(127);
    let mut roomy = make(1024);
    #[cfg(not(target_arch = "wasm32"))]
    tight.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    let before = tight.state_hash();
    assert_eq!(tight.step(), Err(PhysicsError::Capacity(Limit::Contacts)));
    assert_eq!(tight.state_hash(), before);
    tight.reserve(capacity(128)).unwrap();
    for tick in 0..32 {
        tight.step().unwrap();
        roomy.step().unwrap();
        if tick == 0 {
            assert_eq!(tight.events().len(), 128);
        }
        assert_eq!(tight.state_hash(), roomy.state_hash(), "tick {tick}");
    }
}

#[test]
fn many_supports_on_one_body_do_not_drop_contacts() {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    let mut boxes = Vec::new();
    for i in 0..32 {
        let (b, _) = w
            .add_box(
                Pose3::from_translation(Vec3::new(2. * i as f32, 0.5, 0.)),
                Vec3::ONE * 0.5,
                DYNAMIC,
            )
            .unwrap();
        w.set_velocity(b, Vec3::ZERO, Vec3::new(0.1, 0.03, -0.1))
            .unwrap();
        boxes.push(b);
    }
    // The centre box spans more independent supports than there are
    // parallel colors. A serial retry must still publish every pair once.
    let mut supports = Vec::new();
    for i in 0..25 {
        let p = Vec3::new(
            (i % 5) as f32 * 0.18 - 0.36,
            -0.5,
            (i / 5) as f32 * 0.18 - 0.36,
        );
        let (id, _) = w
            .add_box(
                Pose3::from_translation(p),
                Vec3::new(0.08, 0.5, 0.08),
                BodyKind::Fixed,
            )
            .unwrap();
        supports.push(id.key());
    }
    w.step().unwrap();
    for support in supports {
        assert_eq!(
            w.events()
                .iter()
                .filter(|e| e.change == ContactChange::Began && e.pair == [boxes[0].key(), support])
                .count(),
            1
        );
    }
    assert!((w.pose(boxes[0]).unwrap().translation.y() - 0.5).abs() < 0.01);
    assert!(w.pose(boxes[1]).unwrap().translation.y() < 0.5);
}

#[test]
fn sleeping_support_wakes_with_the_same_separation_after_a_solver_change() {
    for from_temporal in [false, true] {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        world
            .add_box(
                Pose3::from_translation(-Vec3::Y),
                Vec3::ONE,
                BodyKind::Fixed,
            )
            .unwrap();
        // This small positive gap is inside the contact skin. Its target
        // normal velocity is negative, whereas its geometric gap is positive.
        let mut add = |p| {
            world
                .add_box(Pose3::from_translation(p), Vec3::ONE * 0.5, DYNAMIC)
                .unwrap()
                .0
        };
        let bottom = add(Vec3::Y * 0.50075);
        let top = add(Vec3::Y * 1.50075);
        let rotors: Vec<_> = (0..40)
            .map(|i| add(Vec3::new(i as f32 * 3., 10., 5.)))
            .collect();
        let spin = Vec3::new(0.3, 0., 0.25);
        if from_temporal {
            for &id in &rotors {
                world.set_velocity(id, Vec3::ZERO, spin).unwrap();
            }
        }
        for _ in 0..80 {
            world.step().unwrap();
        }
        assert!(world.sleeping(bottom).unwrap());
        for &id in &rotors {
            world
                .set_velocity(
                    id,
                    Vec3::ZERO,
                    if from_temporal { Vec3::ZERO } else { spin },
                )
                .unwrap();
        }
        world.impulse(top, -Vec3::Y * 0.1).unwrap();
        let mut bytes = vec![0; world.snapshot_size()];
        world.write_snapshot(&mut bytes).unwrap();
        let mut fresh = PhysicsWorld::prepare(world.config()).unwrap();
        fresh.restore_bytes(&bytes, &[]).unwrap();
        world.step().unwrap();
        fresh.step().unwrap();
        assert_eq!(world.state_hash(), fresh.state_hash());
        assert!(!world.sleeping(bottom).unwrap());
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dense_sweeps_preserve_contact_order_and_capacity_across_ranges() {
    // The rotated bounds overlap all adjacent cells, including the
    // diagonals. Only the immediate neighbours along X actually touch.
    let capacity = |contacts| PhysicsCapacity {
        bodies: 12 * 12 * 12,
        pairs: 20_000,
        contacts,
        joints: 0,
    };
    let make = |contacts| {
        let mut world = PhysicsWorld::prepare(PhysicsConfig {
            capacity: capacity(contacts),
            ..Default::default()
        })
        .unwrap();
        let rotation =
            sashiko_math::Rotation3::from_unnormalized([0.075, 0.075, 0.075, 1.]).unwrap();
        let mut ids = Vec::new();
        for i in 0..12 * 12 * 12 {
            let p = Vec3::new(
                (i % 12) as f32 * 0.985,
                ((i / 12) % 12) as f32 * 1.1,
                (i / 144) as f32 * 1.1,
            );
            let (id, _) = world
                .add_box(Pose3::new(p, rotation), Vec3::ONE * 0.5, DYNAMIC)
                .unwrap();
            world
                .set_velocity(id, Vec3::ZERO, Vec3::new(0.12, 0.2, 0.25))
                .unwrap();
            ids.push(id);
        }
        (world, ids)
    };
    let (mut serial, a) = make(20_000);
    let (mut parallel, b) = make(1);
    parallel.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    let before = parallel.state_hash();
    assert_eq!(
        parallel.step(),
        Err(PhysicsError::Capacity(Limit::Contacts))
    );
    assert_eq!(parallel.state_hash(), before);
    parallel.reserve(capacity(4096)).unwrap();
    for tick in 0..6 {
        if (1..4).contains(&tick) {
            for (world, ids) in [(&mut serial, &a), (&mut parallel, &b)] {
                for (i, &id) in ids.iter().enumerate() {
                    let impulse = if i % 2 == 0 { 0.02 } else { -0.03 };
                    world.impulse(id, Vec3::Z * impulse).unwrap();
                }
            }
        }
        serial.step().unwrap();
        parallel.step().unwrap();
        if tick == 0 {
            assert_eq!(parallel.events().len(), 11 * 12 * 12);
        }
        assert_eq!(parallel.state_hash(), serial.state_hash(), "tick {tick}");
    }
}
