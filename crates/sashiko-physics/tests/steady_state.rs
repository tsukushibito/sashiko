//! A standalone test executable. Count all threads, including the real workers,
//! without running a test supervisor concurrently with the measurement.
use sashiko_heap::{CountingAllocator, HeapSnapshot};
use sashiko_math::{Pose3, Vec3};
use sashiko_physics::{BodyKind, PhysicsWorld};

#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

fn report(label: &str, times: &mut [std::time::Duration]) {
    times.sort_unstable();
    println!(
        "{label} n={} median={:?} p95={:?}",
        times.len(),
        times[times.len() / 2],
        times[(95 * times.len()).div_ceil(100) - 1]
    );
}

fn cloth() {
    use sashiko_physics::cloth::{Capsule, Cloth, ClothAsset, Fabric, Particle, Settings, Step};
    let points = std::array::from_fn::<_, 130, _>(|i| {
        let (s, c) = (std::f32::consts::TAU * (i % 13) as f32 / 13.).sin_cos();
        Particle {
            rest: Vec3::new(0.18 * c, -0.055 * (i / 13) as f32, 0.18 * s),
            backstop: None,
            max_distance: if i < 13 { 0. } else { 0.3 },
        }
    });
    let asset = ClothAsset::tube(&points, 13, Fabric::default()).unwrap();
    let mut cloth = Cloth::new(asset, Settings::default()).unwrap();
    let targets = points.map(|p| p.rest);
    let body = std::array::from_fn::<_, 12, _>(|i| {
        let a = Vec3::new(
            if i % 2 == 0 { -0.09 } else { 0.09 },
            0.25 * (i / 2) as f32,
            0.,
        );
        Capsule {
            a,
            b: a - Vec3::Y * 0.4,
            radii: [0.095, 0.07],
        }
    });
    let step = Step {
        targets: &targets,
        root: Pose3::IDENTITY,
        normals: None,
        previous: &body,
        current: &body,
        ground: Some(-0.7),
        gravity: -Vec3::Y * 9.81,
        wind: Vec3::Z * 5.,
        seconds: 1. / 60.,
    };
    let mut display = targets;
    cloth.settle(step, 30).unwrap();
    let mut times = [std::time::Duration::ZERO; 1200];
    let before = HeapSnapshot::now();
    let mut previous = body;
    for (frame, t) in times.iter_mut().enumerate() {
        let mut current = body;
        let stride = (frame as f32 * std::f32::consts::TAU / 60.).sin() * 0.075;
        current[0].b += Vec3::Z * stride;
        current[1].b += Vec3::Z * (-stride);
        let start = std::time::Instant::now();
        cloth
            .step(Step {
                previous: &previous,
                current: &current,
                ..step
            })
            .unwrap();
        *t = start.elapsed();
        previous = current;
        cloth.interpolate(0.5, &mut display).unwrap();
        std::hint::black_box(&display);
    }
    let cost = HeapSnapshot::now().since(before);
    assert!(cost.is_allocation_free(), "{cost:?}");
    report("cloth 130 particles, 12 capsules, 4 substeps", &mut times);
}

fn cloth_strip() {
    use sashiko_physics::cloth::{Cloth, ClothAsset, Fabric, Particle, Settings, Step};
    let points = std::array::from_fn::<_, 32, _>(|i| Particle {
        rest: Vec3::new((i % 8) as f32 * 0.06, -0.09 * (i / 8) as f32, 0.),
        max_distance: if i < 8 { 0. } else { 0.2 },
        backstop: Some(0.005),
    });
    let asset = ClothAsset::strip(&points, 8, Fabric::default()).unwrap();
    let mut cloth = Cloth::new(
        asset,
        Settings {
            follow_target_lengths: true,
            deformation_inertia: 0.65,
            ..Settings::default()
        },
    )
    .unwrap();
    let rest = points.map(|p| p.rest);
    let step = Step {
        targets: &rest,
        normals: Some(&[Vec3::Z; 32]),
        root: Pose3::IDENTITY,
        previous: &[],
        current: &[],
        ground: None,
        gravity: -Vec3::Y * 9.81,
        wind: -Vec3::Z * 5.,
        seconds: 1. / 60.,
    };
    cloth.settle(step, 30).unwrap();
    let mut times = [std::time::Duration::ZERO; 1200];
    let before = HeapSnapshot::now();
    for (frame, t) in times.iter_mut().enumerate() {
        let angle = frame as f32 * std::f32::consts::TAU / 120.;
        let targets = rest.map(|p| p + Vec3::X * ((p.x() - 0.21) * 0.2 * (1. - angle.cos())));
        let (s, c) = (angle.sin() * 0.2).sin_cos();
        let normals = [Vec3::new(s, 0., c); 32];
        let start = std::time::Instant::now();
        cloth
            .step(Step {
                targets: &targets,
                normals: Some(&normals),
                ..step
            })
            .unwrap();
        *t = start.elapsed();
        std::hint::black_box(cloth.positions());
    }
    let cost = HeapSnapshot::now().since(before);
    assert!(cost.is_allocation_free(), "{cost:?}");
    report(
        "cloth 32 particles, backstop + target lengths, 4 substeps",
        &mut times,
    );
}

fn main() {
    if std::env::args_os().any(|arg| arg == "--list") {
        println!("steady_state: test");
        return;
    }
    if std::env::args_os().any(|arg| arg == "--ignored" || arg == "--bench") {
        return;
    }
    cloth();
    cloth_strip();
    fixed_walk();
    prepared_tiles_and_slot_reuse();
    #[cfg(not(target_arch = "wasm32"))]
    {
        parallel_and_rollback();
        piles();
        changing_stacks_and_single_contacts_match_serial();
        dense_sweeps_preserve_contact_order_and_capacity_across_ranges();
    }

    let mut world = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    world
        .add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(32., 1., 32.),
            BodyKind::Fixed,
        )
        .unwrap();
    let (body, _) = world
        .add_box(
            Pose3::from_translation(Vec3::Y * 0.5),
            Vec3::ONE * 0.5,
            BodyKind::Dynamic {
                lock_rotation: true,
            },
        )
        .unwrap();
    for _ in 0..240 {
        world.step().unwrap();
    }
    for push in [false, true] {
        let mut times = [std::time::Duration::ZERO; 90];
        let before = HeapSnapshot::now();
        for time in &mut times {
            let clock = std::time::Instant::now();
            if push {
                world.impulse(body, Vec3::X * 0.12).unwrap();
            }
            world.step().unwrap();
            *time = clock.elapsed();
        }
        let cost = HeapSnapshot::now().since(before);
        assert!(cost.is_allocation_free(), "{cost:?}");
        let p = world.pose(body).unwrap().translation;
        report(if push { "impulse" } else { "rest" }, &mut times);
        println!(
            "push={push} calls={:?} pos={p:?}",
            cost.events.map(|event| event.calls)
        );
        assert!((p.y() - 0.5).abs() < 0.02);
        assert_eq!(p.x() > 1., push);
    }
}

fn prepared_tiles_and_slot_reuse() {
    use sashiko_math::Aabb3;
    use sashiko_physics::{Bodies, PhysicsCapacity, PhysicsConfig, PreparedStaticMesh};
    use sashiko_terrain::HeightGrid;
    let grid = HeightGrid::sample(-Vec3::X - Vec3::Z, 16, 0.125, |x, z| x * z).unwrap();
    let mesh = PreparedStaticMesh::from_grid(&grid).unwrap();
    let mut w = PhysicsWorld::prepare(PhysicsConfig {
        capacity: PhysicsCapacity::queries(2),
        ..Default::default()
    })
    .unwrap();
    let start = HeapSnapshot::now();
    for _ in 0..120 {
        let (floor, col) = mesh.install(&mut w).unwrap();
        let temp = w
            .add_box(
                Pose3::from_translation(Vec3::X * 5.),
                Vec3::ONE,
                BodyKind::Fixed,
            )
            .unwrap()
            .0;
        w.synchronize();
        let down = -Vec3::Y * 2.;
        let half = Vec3::ONE * 0.0625;
        let bounds = Aabb3::from_center_half_extents(Vec3::Y, half);
        for hit in [
            w.ray(Vec3::Y, down, Bodies::Fixed),
            w.sweep_ball(Vec3::Y, 0.0625, down, Bodies::Fixed),
            w.sweep_box(bounds, down, Bodies::Fixed),
        ] {
            assert_eq!(hit.unwrap().collider, col);
        }
        assert!(w.overlaps_box(
            Aabb3::from_center_half_extents(Vec3::ZERO, half),
            Bodies::Fixed
        ));
        w.remove_body(floor).unwrap();
        w.remove_body(temp).unwrap();
        w.synchronize();
        assert!(w.ray(Vec3::Y, -Vec3::Y * 2., Bodies::Fixed).is_none());
    }
    let cost = HeapSnapshot::now().since(start);
    assert!(cost.is_allocation_free(), "{cost:?}");
}

// Use the original, fixed sequence even if a controller would reach the
// target earlier. Installation, retirement, and the dodge are outside the
// four timed windows, as in sashiko's open_world example.
fn fixed_walk() {
    use sashiko_physics::{Bodies, CapsuleMotor};
    let mut w = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let motor = CapsuleMotor::new(0.3, 1.8, 0.25, 0.8, 0.2).unwrap();
    let install = |w: &mut PhysicsWorld, cell: usize| {
        let [l, r] = [[0., 1.], [1., 1.], [1., 0.]][cell];
        let x = cell as f32 * 8.;
        let points = [
            Vec3::new(x, l, 3.),
            Vec3::new(x, l, 5.),
            Vec3::new(x + 8., r, 3.),
            Vec3::new(x + 8., r, 5.),
        ];
        let floor = w
            .add_static_mesh(Pose3::IDENTITY, &points, &[[0, 1, 2], [2, 1, 3]])
            .unwrap();
        let wall = (cell == 2).then(|| {
            w.add_box(
                Pose3::from_translation(Vec3::new(21., 1., 4.)),
                Vec3::new(0.1, 2., 1.),
                BodyKind::Fixed,
            )
            .unwrap()
            .0
        });
        w.synchronize();
        (floor.0, wall)
    };
    let mut pos = Vec3::new(4., 0.52, 4.);
    let mut current = install(&mut w, 0);
    let advance = |w: &PhysicsWorld, pos: &mut Vec3, dx: f32| {
        let step = motor.resolve(w, *pos, Vec3::new(dx, -0.025, 0.), Bodies::Fixed);
        let ground = step.ground.expect("lost support");
        assert!(ground.normal.y() > 0.99 && !step.sliding && !step.hit_ceiling);
        *pos += step.translation;
    };
    let mut total = HeapSnapshot::default();
    for (cell, steps, dx) in [
        (1, 116, 0.0625),
        (2, 110, 0.0625),
        (1, 129, -0.0625),
        (0, 110, -0.0625),
    ] {
        for _ in 0..16 {
            advance(&w, &mut pos, dx);
        }
        let next = install(&mut w, cell);
        let before = HeapSnapshot::now();
        for _ in 0..steps {
            let x = pos.x();
            advance(&w, &mut pos, dx);
            assert!((pos.x() - x) * dx.signum() > 0.05);
        }
        total.accumulate(HeapSnapshot::now().since(before));
        assert!(
            (pos.x() - (4. + cell as f32 * 8.)).abs() < 0.2,
            "{cell} {pos:?}"
        );
        w.remove_body(current.0).unwrap();
        if let Some(wall) = current.1 {
            w.remove_body(wall).unwrap();
        }
        w.synchronize();
        current = next;
        if cell == 2 {
            for _ in 0..4 {
                advance(&w, &mut pos, 0.5);
            }
            assert!((pos.x() - 20.594).abs() < 0.001);
        }
    }
    println!(
        "465 fixed walking ticks: {:?} final {pos:?}",
        total.events.map(|e| e.calls)
    );
    assert!(total.is_allocation_free(), "{total:?}");
}

#[cfg(not(target_arch = "wasm32"))]
fn parallel_and_rollback() {
    use sashiko_physics::{Bodies, RayQuery};
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    w.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    w.add_box(
        Pose3::from_translation(-Vec3::Y),
        Vec3::new(512., 1., 4.),
        BodyKind::Fixed,
    )
    .unwrap();
    let keys: Vec<_> = (0..80)
        .map(|i| {
            w.add_box(
                Pose3::from_translation(Vec3::new(i as f32 * 2., 0.5, 0.)),
                Vec3::ONE * 0.5,
                BodyKind::Dynamic {
                    lock_rotation: true,
                },
            )
            .unwrap()
            .0
            .key()
        })
        .collect();
    let mut checkpoint = w.snapshot().unwrap();
    let mut storage = vec![0; 128 * 1024];
    let batch = [RayQuery {
        origin: Vec3::Y * 2.,
        delta: Vec3::Y * (-4.),
        bodies: Bodies::All,
    }; 256];
    let mut out = [None; 256];
    for _ in 0..12 {
        w.step().unwrap();
        w.rays(&batch, &mut out).unwrap();
    }
    let mut times = [std::time::Duration::ZERO; 120];
    let start = HeapSnapshot::now();
    for (tick, time) in times.iter_mut().enumerate() {
        let clock = std::time::Instant::now();
        checkpoint.capture(&w).unwrap();
        let size = w.write_snapshot(&mut storage).unwrap();
        std::hint::black_box(&storage[..size]);
        for &key in &keys {
            let id = w.body_id(key).unwrap();
            w.impulse(id, Vec3::Z * (if tick % 2 == 0 { 0.10 } else { -0.10 }))
                .unwrap();
        }
        w.step().unwrap();
        w.rays(&batch, &mut out).unwrap();
        assert!(out.iter().all(Option::is_some));
        if tick % 17 == 0 {
            w.restore(&checkpoint).unwrap();
        }
        *time = clock.elapsed();
    }
    let cost = HeapSnapshot::now().since(start);
    report(
        "80 bodies, 256 queries + history + serialization",
        &mut times,
    );
    assert!(cost.is_allocation_free(), "{cost:?}");
}

// Exercise the parallel island path, including the change from an idle
// scene to 1,024 active boxes, without a second test thread.
#[cfg(not(target_arch = "wasm32"))]
fn piles() {
    use sashiko_physics::{PhysicsCapacity, PhysicsConfig};
    let start = HeapSnapshot::now();
    let mut world = PhysicsWorld::prepare(PhysicsConfig {
        capacity: PhysicsCapacity {
            bodies: 1025,
            pairs: 4096,
            contacts: 2048,
            joints: 1,
        },
        ..Default::default()
    })
    .unwrap();
    let prepared = HeapSnapshot::now().since(start);
    world.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    let floor = world
        .add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(64., 1., 64.),
            BodyKind::Fixed,
        )
        .unwrap()
        .0;
    let ids: Vec<_> = (0..1024)
        .map(|i| {
            world
                .add_box(
                    Pose3::from_translation(Vec3::new(
                        (i % 32) as f32 * 2. - 31.,
                        0.5 + (i / 512) as f32,
                        ((i / 32) % 16) as f32 * 2. - 15.,
                    )),
                    if i % 3 == 0 {
                        Vec3::new(0.43, 0.5, 0.45)
                    } else {
                        Vec3::ONE * 0.5
                    },
                    BodyKind::Dynamic {
                        lock_rotation: false,
                    },
                )
                .unwrap()
                .0
        })
        .collect();
    let updates: Vec<_> = ids.iter().map(|&id| (id, Vec3::X, Vec3::ZERO)).collect();
    let before = HeapSnapshot::now();
    for _ in 0..80 {
        world.step().unwrap();
    }
    assert!(ids.iter().all(|&id| world.sleeping(id).unwrap()));
    for tick in 0..90 {
        for (index, &id) in ids.iter().enumerate() {
            let z = if index % 2 == 0 { 0.072 } else { -0.072 };
            let kick = Vec3::new(0.096, 0., z);
            if tick == 0 {
                let point = world.pose(id).unwrap().translation + Vec3::Y * 0.2;
                world.impulse_at(id, kick, point).unwrap();
            } else {
                world.impulse(id, kick).unwrap();
            }
        }
        world.step().unwrap();
    }
    world.set_velocities(&updates).unwrap();
    world.remove_body(floor).unwrap();
    world.step().unwrap();
    assert!(world.events().iter().any(|e| e.pair.contains(&floor.key())));
    let cost = HeapSnapshot::now().since(before);
    println!(
        "1024 boxes, prepare bytes={:?} tick calls={:?}",
        prepared.events.map(|e| e.bytes),
        cost.events.map(|e| e.calls)
    );
    assert!(cost.is_allocation_free(), "{cost:?}");
}

// Most boxes can be solved against the floor in isolation. One in
// sixteen also supports a second box. Moving a sample of both kinds
// changes the contact order while leaving most of the history intact.
#[cfg(not(target_arch = "wasm32"))]
fn changing_stacks_and_single_contacts_match_serial() {
    use sashiko_physics::{Limit, PhysicsCapacity, PhysicsConfig, PhysicsError};
    const BASE: usize = 64 * 32;
    const COUNT: usize = BASE + BASE / 16;
    let capacity = |contacts| PhysicsCapacity {
        bodies: COUNT + 1,
        pairs: 2 * COUNT,
        contacts,
        joints: 0,
    };
    let make = |limit| {
        let mut world = PhysicsWorld::prepare(PhysicsConfig {
            capacity: capacity(limit),
            ..Default::default()
        })
        .unwrap();
        world
            .add_box(
                Pose3::from_translation(-Vec3::Y),
                Vec3::new(80., 1., 40.),
                BodyKind::Fixed,
            )
            .unwrap();
        let mut moved = Vec::new();
        for i in 0..COUNT {
            let (cell, y) = if i < BASE {
                (i, 0.5)
            } else {
                ((i - BASE) * 16, 1.5)
            };
            let p = Vec3::new(
                (cell % 64) as f32 * 2. - 63.,
                y,
                (cell / 64) as f32 * 2. - 31.,
            );
            let (id, _) = world
                .add_box(
                    Pose3::from_translation(p),
                    Vec3::ONE * 0.5,
                    BodyKind::Dynamic {
                        lock_rotation: true,
                    },
                )
                .unwrap();
            if cell % 64 == 3 || (i >= BASE && cell % 64 == 0) {
                moved.push((id, p));
            }
        }
        (world, moved)
    };
    let (mut serial, a) = make(COUNT);
    let (mut parallel, b) = make(COUNT - 1);
    parallel.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));

    let original = parallel.state_hash();
    let start = HeapSnapshot::now();
    assert_eq!(
        parallel.step(),
        Err(PhysicsError::Capacity(Limit::Contacts))
    );
    assert_eq!(parallel.state_hash(), original);
    let mut cost = HeapSnapshot::now().since(start);
    parallel.reserve(capacity(COUNT)).unwrap();

    let start = HeapSnapshot::now();
    for tick in 0..4 {
        for (world, moved) in [(&mut serial, &a), (&mut parallel, &b)] {
            if tick == 1 || tick == 2 {
                for &(id, p) in moved {
                    world
                        .set_translation(id, if tick == 1 { p + Vec3::Y } else { p })
                        .unwrap();
                }
            }
            world.step().unwrap();
        }
        let changes = match tick {
            0 => COUNT,
            1 | 2 => a.len(),
            _ => 0,
        };
        assert_eq!(parallel.events().len(), changes);
        assert_eq!(parallel.state_hash(), serial.state_hash(), "tick {tick}");
    }
    cost.accumulate(HeapSnapshot::now().since(start));
    assert!(cost.is_allocation_free(), "{cost:?}");
}

#[cfg(not(target_arch = "wasm32"))]
fn dense_sweeps_preserve_contact_order_and_capacity_across_ranges() {
    use sashiko_physics::{Limit, PhysicsCapacity, PhysicsConfig, PhysicsError};
    const DYNAMIC: BodyKind = BodyKind::Dynamic {
        lock_rotation: false,
    };
    // Padded bounds include all 26 neighbours inside the grid. The
    // larger central gap along Y excludes one plane of cross-layer pairs
    // from the exact sweeps. Only neighbours along X actually touch.
    const ALL: usize = (34 * 34 * 34 - 12 * 12 * 12) / 2;
    const SWEPT: usize = ALL - 34 * 34;
    let capacity = |pairs, contacts| PhysicsCapacity {
        bodies: 12 * 12 * 12,
        pairs,
        contacts,
        joints: 0,
    };
    let make = |pairs, contacts| {
        let mut world = PhysicsWorld::prepare(PhysicsConfig {
            capacity: capacity(pairs, contacts),
            ..Default::default()
        })
        .unwrap();
        let rotation =
            sashiko_math::Rotation3::from_unnormalized([0.075, 0.075, 0.075, 1.]).unwrap();
        let mut ids = Vec::new();
        for i in 0..12 * 12 * 12 {
            let row = (i / 12) % 12;
            let p = Vec3::new(
                (i % 12) as f32 * 0.985,
                row as f32 * 1.1 + if row < 6 { 0. } else { 0.23 },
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
    let (mut serial, a) = make(20_000, 20_000);
    let (mut parallel, b) = make(SWEPT - 1, 1);
    parallel.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    let before = parallel.state_hash();
    let start = HeapSnapshot::now();
    assert_eq!(parallel.step(), Err(PhysicsError::Capacity(Limit::Pairs)));
    assert_eq!(parallel.state_hash(), before);
    let mut cost = HeapSnapshot::now().since(start);
    parallel.reserve(capacity(SWEPT, 1)).unwrap();
    let start = HeapSnapshot::now();
    assert_eq!(
        parallel.step(),
        Err(PhysicsError::Capacity(Limit::Contacts))
    );
    assert_eq!(parallel.state_hash(), before);
    cost.accumulate(HeapSnapshot::now().since(start));
    parallel.reserve(capacity(20_000, 4096)).unwrap();
    let start = HeapSnapshot::now();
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
    cost.accumulate(HeapSnapshot::now().since(start));
    println!(
        "1728 dense boxes, failure and retry calls={:?}",
        cost.events.map(|e| e.calls)
    );
    assert!(cost.is_allocation_free(), "{cost:?}");
}
