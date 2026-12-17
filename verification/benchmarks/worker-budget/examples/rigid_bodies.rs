//! Native comparison against the retired Rapier configuration.
//! Arguments are dynamic box count, participants, trials and scene.
//! Add `settle` to a scatter or drop scene to track ground penetration and sleep.
//! Add `pools` with `--features physics-rayon` to compare schedulers.
//! Enable `physics-heap` separately to count the allocator calls during each push interval.
//! A zero budget compares the defaults. Otherwise both use the given budget.
//! cargo run -p sashiko-worker-budget --release --example rigid_bodies -- 256 4 10 locked
use rapier3d::prelude as r;
use sashiko_jobs::SharedJobs;
use sashiko_math::{Pose3, Vec3};
use sashiko_physics::{Bodies, BodyId, BodyKind, PhysicsCapacity, PhysicsConfig, PhysicsWorld};
use std::{hint::black_box, time::Instant};

#[cfg(feature = "physics-heap")]
#[global_allocator]
static HEAP: sashiko_heap::CountingAllocator<std::alloc::System> =
    sashiko_heap::CountingAllocator::new(std::alloc::System);

const WARMUP: usize = 240;
const SAMPLES: usize = 90;

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Locked,
    Velocity,
    Free,
    Sparse,
    Stack(usize),
    Tumble(usize),
    Packed,
    Mixed,
    Close,
    Airborne,
    Oblique,
    Scatter {
        layers: usize,
        spacing: f32,
        cuboids: bool,
    },
}

trait Simulation {
    type Id: Copy;
    fn insert(&mut self, pos: Vec3, half: Vec3, kind: BodyKind) -> Self::Id;
    fn step(&mut self);
    fn impulse(&mut self, id: Self::Id, impulse: Vec3);
    fn override_motion(&mut self, edits: &[(Self::Id, Vec3, Vec3)]);
    fn position(&self, id: Self::Id) -> Vec3;
    fn bottom_and_sleep(&self, id: Self::Id, half: Vec3) -> (f32, bool);
    fn probe(&self, origin: Vec3, delta: Vec3) -> (Vec3, Vec3);
}

impl Simulation for PhysicsWorld {
    type Id = BodyId;
    fn insert(&mut self, pos: Vec3, half: Vec3, kind: BodyKind) -> BodyId {
        self.add_box(Pose3::from_translation(pos), half, kind)
            .unwrap()
            .0
    }
    fn step(&mut self) {
        self.step().unwrap();
    }
    fn impulse(&mut self, id: BodyId, impulse: Vec3) {
        self.impulse(id, impulse).unwrap();
    }
    fn override_motion(&mut self, edits: &[(BodyId, Vec3, Vec3)]) {
        self.set_velocities(edits).unwrap();
    }
    fn position(&self, id: BodyId) -> Vec3 {
        self.pose(id).unwrap().translation
    }
    fn bottom_and_sleep(&self, id: BodyId, half: Vec3) -> (f32, bool) {
        let pose = self.pose(id).unwrap();
        let radius = |v| pose.transform_vector(v).y().abs();
        let bottom = pose.translation.y()
            - radius(Vec3::X * half.x())
            - radius(Vec3::Y * half.y())
            - radius(Vec3::Z * half.z());
        (bottom, self.sleeping(id).unwrap())
    }
    fn probe(&self, origin: Vec3, delta: Vec3) -> (Vec3, Vec3) {
        let hit = black_box(self.ray(origin, delta, Bodies::All).unwrap());
        (hit.point, hit.normal)
    }
}

impl Simulation for r::PhysicsWorld {
    type Id = r::RigidBodyHandle;
    fn insert(&mut self, pos: Vec3, half: Vec3, kind: BodyKind) -> Self::Id {
        let body = match kind {
            BodyKind::Fixed => r::RigidBodyBuilder::fixed(),
            BodyKind::Dynamic {
                lock_rotation: true,
            } => r::RigidBodyBuilder::dynamic().lock_rotations(),
            BodyKind::Dynamic {
                lock_rotation: false,
            } => r::RigidBodyBuilder::dynamic(),
        };
        self.insert(
            body.translation(r::Vector::from_array(pos.to_array())),
            r::ColliderBuilder::cuboid(half.x(), half.y(), half.z()),
        )
        .0
    }
    fn step(&mut self) {
        self.step();
    }
    fn impulse(&mut self, id: Self::Id, impulse: Vec3) {
        self.bodies[id].apply_impulse(r::Vector::from_array(impulse.to_array()), true);
    }
    fn override_motion(&mut self, edits: &[(Self::Id, Vec3, Vec3)]) {
        for &(id, linear, angular) in edits {
            let body = &mut self.bodies[id];
            body.set_linvel(r::Vector::from_array(linear.to_array()), true);
            body.set_angvel(r::Vector::from_array(angular.to_array()), true);
        }
    }
    fn position(&self, id: Self::Id) -> Vec3 {
        self.bodies[id].translation().to_array().into()
    }
    fn bottom_and_sleep(&self, id: Self::Id, half: Vec3) -> (f32, bool) {
        let body = &self.bodies[id];
        let radius = |v: Vec3| {
            (*body.rotation() * r::Vector::from_array(v.to_array()))
                .y
                .abs()
        };
        let bottom = body.translation().y
            - radius(Vec3::X * half.x())
            - radius(Vec3::Y * half.y())
            - radius(Vec3::Z * half.z());
        (bottom, body.is_sleeping())
    }
    fn probe(&self, origin: Vec3, delta: Vec3) -> (Vec3, Vec3) {
        let ray = r::Ray::new(
            r::Vector::from_array(origin.to_array()),
            r::Vector::from_array(delta.to_array()),
        );
        let (id, hit) = self
            .cast_ray_and_get_normal(&ray, 1., true, r::QueryFilter::default())
            .unwrap();
        let point = origin + delta * hit.time_of_impact;
        black_box((id, hit.normal, hit.time_of_impact, point));
        (point, hit.normal.to_array().into())
    }
}

fn timing(mut run: impl FnMut()) -> [u128; 2] {
    let mut ns = [0; SAMPLES];
    for t in &mut ns {
        let start = Instant::now();
        run();
        *t = start.elapsed().as_nanos();
    }
    ns.sort_unstable();
    [ns[SAMPLES / 2], ns[(95 * SAMPLES).div_ceil(100) - 1]]
}

struct Push {
    times: [u128; 2],
    #[cfg(feature = "physics-heap")]
    heap: sashiko_heap::HeapSnapshot,
}

impl Push {
    fn measure(run: impl FnMut()) -> Self {
        #[cfg(feature = "physics-heap")]
        let before = sashiko_heap::HeapSnapshot::now();
        let times = timing(run);
        #[cfg(feature = "physics-heap")]
        let heap = sashiko_heap::HeapSnapshot::now().since(before);
        Self {
            times,
            #[cfg(feature = "physics-heap")]
            heap,
        }
    }
    fn report(self, dx: f32, height_change: f32) {
        let [push, push95] = self.times;
        print!("{push},{push95},{dx:.7},{height_change:.7}");
        #[cfg(feature = "physics-heap")]
        for event in self.heap.events {
            print!(",{}", event.calls);
        }
        println!();
    }
}

fn scatter_half(i: usize, cuboids: bool) -> Vec3 {
    if cuboids && !i.is_multiple_of(3) {
        Vec3::new(
            0.4 + (i % 5) as f32 * 0.025,
            0.5,
            0.49 - (i % 7) as f32 * 0.02,
        )
    } else {
        Vec3::ONE * 0.5
    }
}

// Keep the pose and sleep scans out of both the normal timing mode and the
// accumulated simulation time. Different engines can take different numbers
// of steps to settle after the last impulse, or hit the horizon still awake.
fn settle<S: Simulation>(world: &mut S, bodies: &[(S::Id, Vec3, Vec3)], cuboids: bool) {
    let mut penetration = 0f32;
    let mut peak = 0;
    let mut total = std::time::Duration::ZERO;
    let mut driven = std::time::Duration::ZERO;
    const HORIZON: usize = 1500;
    for tick in 1..=HORIZON {
        let start = Instant::now();
        if tick <= SAMPLES {
            for &(id, kick, _) in bodies {
                world.impulse(id, kick);
            }
        }
        world.step();
        total += start.elapsed();
        if tick == SAMPLES {
            driven = total;
        }
        let mut active = 0;
        for (i, &(id, _, _)) in bodies.iter().enumerate() {
            let (y, asleep) = world.bottom_and_sleep(id, scatter_half(i, cuboids));
            assert!(y.is_finite());
            if -y > penetration {
                penetration = -y;
                peak = tick;
            }
            active += usize::from(!asleep);
        }
        if (tick >= SAMPLES && active == 0) || tick == HORIZON {
            println!(
                "{tick},{active},{penetration:.9},{peak},{},{}",
                driven.as_nanos(),
                (total - driven).as_nanos()
            );
            break;
        }
    }
}

// Distinct directions and initial offsets prevent neighbouring columns
// from following one trajectory. The same seed is reset for every engine.
// A falling pile has no initial interval at rest, so leave the three
// static measurements empty rather than reporting zero time.
fn scatter(
    world: &mut impl Simulation,
    n: usize,
    layers: usize,
    spacing: f32,
    cuboids: bool,
    settling: bool,
) {
    let width = (n / layers).isqrt() + 1;
    let space = (2. * width as f32 + 5.).max(128.);
    world.insert(-Vec3::Y, Vec3::new(space, 1., space), BodyKind::Fixed);
    let mut seed = 70965u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16_777_216.
    };
    let mut bodies = Vec::with_capacity(n);
    for i in 0..n {
        let column = i / layers;
        let offset = if layers > 1 { 0.5 * (spacing - 1.) } else { 0. };
        let x = (column % width) as f32 - width as f32 * 0.5;
        let z = (column / width) as f32 - width as f32 * 0.5;
        let y = if layers > 1 {
            0.6 + 1.18 * (i % layers) as f32 + 0.16 * next()
        } else {
            0.5
        };
        let p = Vec3::new(
            x * spacing + offset * (next() - 0.5),
            y,
            z * spacing + offset * (next() - 0.5),
        );
        let half = scatter_half(i, cuboids);
        let id = world.insert(
            p,
            half,
            BodyKind::Dynamic {
                lock_rotation: false,
            },
        );
        let angle = next() * std::f32::consts::TAU;
        let kick = Vec3::new(angle.cos(), 0., angle.sin()) * 0.12;
        bodies.push((id, kick, p));
    }
    for _ in 0..if layers > 1 { 6 } else { WARMUP } {
        world.step();
    }
    if settling {
        return settle(world, &bodies, cuboids);
    }
    let push = Push::measure(|| {
        for &(id, kick, _) in &bodies {
            world.impulse(id, kick);
        }
        world.step();
    });
    let mut height_change = 0f32;
    let mut movement = 0f32;
    for &(id, _, start) in &bodies {
        let p = world.position(id);
        assert!(p.to_array().iter().all(|v| v.is_finite()));
        assert!(
            p.y() > if cuboids { 0.27 } else { 0.4 },
            "body below floor: {p:?}"
        );
        height_change = height_change.max((p.y() - start.y()).abs());
        movement += p.distance_squared(start);
    }
    assert!(movement > n as f32 * 0.001);
    let (first, _, start) = bodies[0];
    let dx = world.position(first).x() - start.x();
    print!(",,,");
    push.report(dx, height_change);
}

fn measure(world: &mut impl Simulation, n: usize, scene: Scene, settling: bool) {
    if let Scene::Scatter {
        layers,
        spacing,
        cuboids,
    } = scene
    {
        return scatter(world, n, layers, spacing, cuboids, settling);
    }
    let width = ((n.max(256) - 1).isqrt() + 1).next_power_of_two();
    let space = 2. * width as f32;
    world.insert(-Vec3::Y, Vec3::new(space, 1., space), BodyKind::Fixed);
    let spacing = match scene {
        Scene::Close => 1.3,
        Scene::Packed => 1.,
        _ => 2.,
    };
    let grid = |i: usize| {
        let offset = width as f32 - 1.;
        Vec3::new(
            spacing * ((i % width) as f32 - offset * 0.5),
            0.5,
            spacing * ((i / width) as f32 - offset * 0.5),
        )
    };
    let initial = |i: usize| match scene {
        Scene::Stack(h) | Scene::Tumble(h) => grid(i / h) + Vec3::Y * (i % h) as f32,
        Scene::Oblique => grid(i / 2) + Vec3::Y * (i % 2) as f32,
        Scene::Mixed => {
            grid(2 * (i / 3) + usize::from(i % 3 == 2)) + Vec3::Y * u8::from(i % 3 == 1) as f32
        }
        _ => grid(i),
    };
    let kind = BodyKind::Dynamic {
        lock_rotation: !matches!(scene, Scene::Free | Scene::Tumble(_) | Scene::Oblique),
    };
    let ids: Vec<_> = (0..n)
        .map(|i| world.insert(initial(i), Vec3::ONE * 0.5, kind))
        .collect();
    for _ in 0..WARMUP {
        world.step();
    }
    // A whole interval is measurable even when one sleeping tick rounds to zero.
    let start = Instant::now();
    for _ in 0..SAMPLES {
        world.step();
    }
    let rest = start.elapsed().as_nanos() as f64 / SAMPLES as f64;
    // Check the expected face (or the ground where a column is empty)
    // outside the timed loop. All engines see the same ray sequence.
    let top = match scene {
        Scene::Stack(h) | Scene::Tumble(h) => h.max(4) as f32,
        _ => 4.,
    };
    for i in 0..256 {
        let (point, normal) = world.probe(grid(i) + Vec3::Y * top, -Vec3::Y * (top + 2.));
        let (first, layers) = match scene {
            Scene::Stack(h) | Scene::Tumble(h) => (h * i, h),
            Scene::Oblique => (2 * i, 2),
            Scene::Mixed => (3 * (i / 2) + 2 * (i % 2), 2 - i % 2),
            _ => (i, 1),
        };
        let height = n.saturating_sub(first).min(layers) as f32;
        assert!((point.y() - height).abs() < 0.03 && normal.y() > 0.99);
    }
    let [ray, ray95] = timing(|| {
        for i in 0..256 {
            world.probe(grid(i) + Vec3::Y * top, -Vec3::Y * (top + 2.));
        }
    });
    let active = |i: usize| scene != Scene::Sparse || (i / width).is_multiple_of(16);
    let moving: Vec<_> = ids
        .iter()
        .enumerate()
        .filter_map(|(i, &id)| active(i).then_some(id))
        .collect();
    // A small fraction of free-flight bodies must not disable reuse
    // for the rest of the world. Launch them once, outside the samples.
    let airborne = |i: usize| scene == Scene::Airborne && i.is_multiple_of(16);
    for (i, &id) in ids.iter().enumerate() {
        if airborne(i) {
            world.impulse(id, Vec3::Y * 9.);
        }
    }
    let impulse = if scene == Scene::Oblique {
        Vec3::new(0.096, 0., 0.072)
    } else {
        Vec3::X * 0.12
    };
    let push = if scene == Scene::Velocity {
        let updates: Vec<_> = ids
            .iter()
            .map(|&id| (id, Vec3::X * 2., Vec3::ZERO))
            .collect();
        Push::measure(|| {
            world.override_motion(&updates);
            world.step();
        })
    } else {
        Push::measure(|| {
            for &id in &moving {
                world.impulse(id, impulse);
            }
            world.step();
        })
    };
    let dx = world.position(ids[0]).x() - initial(0).x();
    let mut height_change = 0f32;
    for (i, &id) in ids.iter().enumerate() {
        let p = world.position(id);
        let start = initial(i);
        assert!(p.to_array().iter().all(|v| v.is_finite()));
        height_change = height_change.max((p.y() - start.y()).abs());
        if !active(i) {
            assert!((p.x() - start.x()).abs() < 0.02);
        } else if airborne(i) {
            assert!((2.7..3.2).contains(&p.y()) && p.x() > start.x() + 1.);
        } else if matches!(scene, Scene::Tumble(_) | Scene::Oblique) {
            assert!(p.y() > 0.40 && p.x() > start.x());
        } else {
            assert!(p.x() - start.x() > 1. && (p.y() - start.y()).abs() < 0.03);
        }
    }
    if !matches!(scene, Scene::Tumble(_) | Scene::Oblique | Scene::Airborne) {
        assert!(height_change < 0.03, "height error {height_change}");
    }
    print!("{rest:.2},{ray},{ray95},");
    push.report(dx, height_change);
}

#[cfg(not(target_arch = "wasm32"))]
fn workers(threads: usize, dedicated: bool) -> Option<SharedJobs> {
    (threads > 1).then(|| {
        let count = threads.try_into().unwrap();
        if dedicated {
            #[cfg(feature = "physics-rayon")]
            return sashiko_jobs::JobSystem::new_rayon(count).unwrap().into();
            #[cfg(not(feature = "physics-rayon"))]
            panic!("pools requires --features physics-rayon");
        }
        sashiko_jobs::JobSystem::new(count).unwrap().into()
    })
}

#[cfg(target_arch = "wasm32")]
fn workers(_: usize, _: bool) -> Option<SharedJobs> {
    panic!("rigid_bodies requires a native target")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let n: usize = args.next().unwrap().parse().unwrap();
    let threads: usize = args.next().unwrap().parse().unwrap();
    let runs: usize = args.next().unwrap().parse().unwrap();
    let scene = match args.next().as_deref() {
        Some("locked") => Scene::Locked,
        Some("velocity") => Scene::Velocity,
        Some("scatter") => Scene::Scatter {
            layers: 1,
            spacing: 2.,
            cuboids: false,
        },
        Some("crowd") => Scene::Scatter {
            layers: 1,
            spacing: 1.04,
            cuboids: false,
        },
        Some("drop2") => Scene::Scatter {
            layers: 2,
            spacing: 2.,
            cuboids: false,
        },
        Some("drop4") => Scene::Scatter {
            layers: 4,
            spacing: 1.45,
            cuboids: false,
        },
        Some("drop8") => Scene::Scatter {
            layers: 8,
            spacing: 1.16,
            cuboids: false,
        },
        Some("cuboids") => Scene::Scatter {
            layers: 8,
            spacing: 1.16,
            cuboids: true,
        },
        Some("oblique") => Scene::Oblique,
        Some("free") => Scene::Free,
        Some("sparse") => Scene::Sparse,
        Some("stack") => Scene::Stack(2),
        Some("stack8") => Scene::Stack(8),
        Some("tumble") => Scene::Tumble(2),
        Some("tumble4") => Scene::Tumble(4),
        Some("tumble8") => Scene::Tumble(8),
        Some("packed") => Scene::Packed,
        Some("mixed") => Scene::Mixed,
        Some("close") => Scene::Close,
        Some("airborne") => Scene::Airborne,
        _ => panic!(
            "expected locked, velocity, free, oblique, sparse, stack, stack8, mixed, tumble, tumble4, tumble8, close, packed, airborne, scatter, crowd, drop2, drop4, drop8 or cuboids"
        ),
    };
    assert!((1..=65536).contains(&n) && runs > 0);
    // Zero reproduces the prior default configuration (Rapier global
    // parallelism and a serial Sashiko caller). Positive counts match budgets.
    let (pools, settling) = match args.next().as_deref() {
        Some("pools") => (true, false),
        Some("settle") if matches!(scene, Scene::Scatter { .. }) => (false, true),
        None => (false, false),
        _ => panic!("expected pools, settle for scatter/crowd/drop/cuboids, or no fifth argument"),
    };
    assert!(args.next().is_none() && (!pools || threads > 1));
    let jobs = workers(threads, false);
    let dedicated = if pools { workers(threads, true) } else { None };
    if threads > 0 && !pools {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global()
            .unwrap();
    }
    if settling {
        println!("trial,engine,ticks,active,max_penetration_m,peak_tick,push_ns,coast_ns");
    } else {
        print!(
            "trial,engine,rest_mean_ns,rays_p50_ns,rays_p95_ns,push_p50_ns,push_p95_ns,dx_m,max_height_change_m"
        );
        #[cfg(feature = "physics-heap")]
        print!(",alloc,alloc_zeroed,realloc,dealloc");
        println!();
    }
    let mut reference = None;
    for trial in 0..runs {
        for turn in 0..2 {
            let alternate = (trial + turn) % 2 == 0;
            if alternate && !pools {
                let mut world = r::PhysicsWorld::new();
                world.gravity = r::Vector::new(0., -9.81, 0.);
                world.integration_parameters.dt = 1. / 60.;
                print!("{trial},rapier,");
                measure(&mut world, n, scene, settling);
            } else {
                let mut world = PhysicsWorld::prepare(PhysicsConfig {
                    capacity: PhysicsCapacity {
                        bodies: n + 1,
                        pairs: n * 8,
                        contacts: n * 6,
                        joints: 0,
                    },
                    ..Default::default()
                })
                .unwrap();
                if alternate {
                    world.set_workers(dedicated.clone());
                    print!("{trial},dedicated,");
                } else {
                    world.set_workers(jobs.clone());
                    print!("{trial},sashiko,");
                }
                measure(&mut world, n, scene, settling);
                let hash = world.state_hash();
                assert_eq!(
                    *reference.get_or_insert(hash),
                    hash,
                    "different final states in trial {trial}"
                );
            }
        }
    }
}
