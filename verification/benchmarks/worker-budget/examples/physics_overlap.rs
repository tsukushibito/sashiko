//! Compare sharing and splitting the host budget between physics and pose evaluation.
//! cargo run --release -p sashiko-worker-budget --example physics_overlap -- 4096 8 2048 crowd 10
//! The budget includes both hosts in the concurrent cases. Output times are in ns.
use sashiko_animation::{Clip, LocalPose, PoseBatch, PoseWorkspace, Skeleton};
use sashiko_jobs::SharedJobs;
use sashiko_math::{Pose3, Vec3};
use sashiko_physics::{BodyKind, PhysicsCapacity, PhysicsConfig, PhysicsWorld};
use std::{hint::black_box, sync::mpsc::sync_channel, time::Instant};

const SAMPLES: usize = 90;

#[derive(Clone, Copy)]
enum Mode {
    Sequential,
    Shared,
    Split(usize),
}

fn team(participants: usize) -> SharedJobs {
    #[cfg(not(target_arch = "wasm32"))]
    {
        sashiko_jobs::JobSystem::new(participants.try_into().unwrap())
            .unwrap()
            .into()
    }
    #[cfg(target_arch = "wasm32")]
    panic!("physics_overlap requires a native target ({participants} participants)")
}

fn timings(
    mode: Mode,
    mut simulate: impl FnMut(),
    mut animate: impl FnMut() + Send,
) -> [u128; SAMPLES] {
    let mut elapsed = [0; SAMPLES];
    if matches!(mode, Mode::Sequential) {
        for t in &mut elapsed {
            let start = Instant::now();
            simulate();
            animate();
            *t = start.elapsed().as_nanos();
        }
    } else {
        // Start a second host once. Bounded channels include dispatch and
        // join in each sample and disconnect if either host unwinds.
        std::thread::scope(|scope| {
            let (begin, ready) = sync_channel(1);
            let (finish, done) = sync_channel(1);
            scope.spawn(move || {
                finish.send(()).unwrap();
                for _ in 0..SAMPLES {
                    ready.recv().unwrap();
                    animate();
                    finish.send(()).unwrap();
                }
            });
            done.recv().unwrap();
            for t in &mut elapsed {
                let start = Instant::now();
                begin.send(()).unwrap();
                simulate();
                done.recv().unwrap();
                *t = start.elapsed().as_nanos();
            }
        });
    }
    elapsed.sort_unstable();
    elapsed
}

fn run(n: usize, budget: usize, poses: usize, crowd: bool, mode: Mode) -> (u64, [u128; SAMPLES]) {
    let physics = team(match mode {
        Mode::Sequential => budget,
        Mode::Shared => budget - 1,
        Mode::Split(p) => p,
    });
    let animation = match mode {
        Mode::Split(p) => team(budget - p),
        _ => physics.clone(),
    };
    let mut world = PhysicsWorld::prepare(PhysicsConfig {
        capacity: PhysicsCapacity {
            bodies: n + 1,
            pairs: 8 * n,
            contacts: 6 * n,
            joints: 0,
        },
        ..Default::default()
    })
    .unwrap();
    world.set_workers(Some(physics));
    let width = n.isqrt() + 1;
    let space = (2. * width as f32 + 5.).max(128.);
    world
        .add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(space, 1., space),
            BodyKind::Fixed,
        )
        .unwrap();
    let mut seed = 70965u32;
    let mut random = std::iter::from_fn(|| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        Some((seed >> 8) as f32 / 16_777_216.)
    });
    let spacing = if crowd { 1.04 } else { 2. };
    let coord = |i: usize| (i as f32 - width as f32 * 0.5) * spacing;
    let mut bodies = Vec::with_capacity(n);
    for i in 0..n {
        let pos = Vec3::new(coord(i % width), 0.5, coord(i / width));
        let id = world
            .add_box(
                Pose3::from_translation(pos),
                Vec3::ONE * 0.5,
                BodyKind::Dynamic {
                    lock_rotation: !crowd,
                },
            )
            .unwrap()
            .0;
        let dir = if crowd {
            // Match rigid_bodies' crowd seed, skipping the two position samples.
            let angle = random.nth(2).unwrap() * std::f32::consts::TAU;
            Vec3::new(angle.cos(), 0., angle.sin())
        } else {
            Vec3::X
        };
        bodies.push((id, dir * 0.12));
    }
    for _ in 0..240 {
        world.step().unwrap();
    }

    let rig = Skeleton::new((0..32usize).map(|i| i.checked_sub(1)).collect()).unwrap();
    let layout = PoseWorkspace::all(&rig);
    let hz = 60.try_into().unwrap();
    let clip = Clip::new(
        rig,
        vec![LocalPose::new([0.1; 3], [0., 0., 0., 1.], [1.; 3]); 32],
        hz,
        true,
        vec![],
        vec![],
    )
    .unwrap();
    let mut batches: Vec<_> = (0..poses / 4)
        .map(|_| (PoseBatch::new(&layout, 4), 0.))
        .collect();
    let samples = [clip.sample_at(0, hz); 4];
    let evaluate = |(batch, tip): &mut (PoseBatch, f32)| {
        let out = black_box(batch.evaluate(&samples).unwrap());
        *tip = out[3].joint(31).unwrap()[3][0];
    };
    let mut animate = || animation.with(|j| j.scope(|s| s.for_each_mut(&mut batches, evaluate)));
    for _ in 0..8 {
        animate();
    }
    let elapsed = timings(
        mode,
        || {
            for &(id, impulse) in &bodies {
                world.impulse(id, impulse).unwrap();
            }
            world.step().unwrap();
        },
        animate,
    );
    assert!(batches.iter().all(|(_, tip)| (*tip - 3.2).abs() < 1e-4));
    (world.state_hash(), elapsed)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let n: usize = args.next().unwrap().parse().unwrap();
    let budget: usize = args.next().unwrap().parse().unwrap();
    let poses: usize = args.next().unwrap().parse().unwrap();
    let crowd = match args.next().as_deref() {
        Some("single") => false,
        Some("crowd") => true,
        _ => panic!("expected single or crowd"),
    };
    let trials: usize = args.next().unwrap().parse().unwrap();
    assert!(args.next().is_none() && (1..=65536).contains(&n) && trials > 0);
    assert!(budget >= 4 && budget.is_multiple_of(4) && poses >= 4 && poses.is_multiple_of(4));
    let mut modes = [
        Mode::Sequential,
        Mode::Shared,
        Mode::Split(budget / 2),
        Mode::Split(budget / 4 * 3),
        Mode::Split(budget / 4),
    ];
    let mut reference = None;
    println!("trial,mode,p50_ns,p95_ns,state_hash");
    for trial in 0..trials {
        for mode in modes {
            let (hash, elapsed) = run(n, budget, poses, crowd, mode);
            assert_eq!(*reference.get_or_insert(hash), hash);
            let name = match mode {
                Mode::Sequential => "sequential".to_string(),
                Mode::Shared => "shared".to_string(),
                Mode::Split(p) => format!("split{p}_{}", budget - p),
            };
            let median = elapsed[SAMPLES / 2];
            let p95 = elapsed[(95 * SAMPLES).div_ceil(100) - 1];
            println!("{trial},{name},{median},{p95},{hash:016x}");
        }
        modes.rotate_left(1);
    }
}
