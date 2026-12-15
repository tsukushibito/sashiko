//! Same fixed inputs for native, worker-count and WebAssembly replay.
use sashiko_math::{Pose3, Vec3};
use sashiko_physics::{
    Bodies, BodyKind, CapsuleMotor, Determinism, PhysicsConfig, PhysicsWorld, RayQuery,
};

pub const TICKS: usize = 240;

pub fn replay(
    workers: Option<sashiko_jobs::SharedJobs>,
    mut at_checkpoint: impl FnMut(&mut PhysicsWorld),
) -> [u64; TICKS] {
    let mut world = PhysicsWorld::prepare(PhysicsConfig {
        determinism: Determinism::CrossPlatform,
        ..Default::default()
    })
    .unwrap();
    world.set_workers(workers);
    world
        .add_box(
            Pose3::from_translation(-Vec3::Y),
            Vec3::new(96., 1., 96.),
            BodyKind::Fixed,
        )
        .unwrap();
    let dynamic = BodyKind::Dynamic {
        lock_rotation: false,
    };
    let mut keys = Vec::new();
    for i in 0..48 {
        let pos = Vec3::new((i as f32 - 24.) * 1.8, 0.5 + (i % 3) as f32 * 0.125, 0.);
        let id = world
            .add_box(Pose3::from_translation(pos), Vec3::ONE * 0.5, dynamic)
            .unwrap()
            .0;
        keys.push(id.key());
    }
    // The first half tips in one plane, the second has multi-axis
    // rotations. Job boundaries can put neighboring columns in a single
    // SIMD batch on one team and in separate scalar solves on another.
    let mut columns = Vec::new();
    for column in 0..16 {
        for layer in 0..3 {
            let pos = Vec3::new((column as f32 - 8.) * 5., 0.5 + layer as f32, -16.);
            let (id, _) = world
                .add_box(Pose3::from_translation(pos), Vec3::ONE * 0.5, dynamic)
                .unwrap();
            columns.push(id.key());
        }
    }
    // A group of touching boxes with different inertias. Off-centre
    // impulses wake it before the checkpoint and change the contact graph.
    let mut pile = Vec::new();
    for i in 0..96 {
        let pos = Vec3::new(
            (i % 8) as f32 - 3.5,
            0.5 + (i / 48) as f32,
            14. + ((i / 8) % 6) as f32,
        );
        let shape = if i % 3 == 1 {
            Vec3::new(0.42, 0.5, 0.5)
        } else {
            Vec3::ONE * 0.5
        };
        let (id, _) = world
            .add_box(Pose3::from_translation(pos), shape, dynamic)
            .unwrap();
        pile.push(id.key());
    }
    let mut feet = Vec3::new(-5., 0.006, 3.);
    let motor = CapsuleMotor::new(0.3, 1.8, 0.25, 0.8, 0.2).unwrap();
    let rays: [RayQuery; 129] = std::array::from_fn(|i| RayQuery {
        origin: Vec3::new((i as f32 - 64.) * 0.5, 5., 0.),
        delta: -Vec3::Y * 8.,
        bodies: Bodies::All,
    });
    let mut hits = [None; 129];
    std::array::from_fn(|tick| {
        if tick == 100 {
            world.remove_body(world.body_id(keys[5]).unwrap()).unwrap();
            keys[5] = world
                .add_box(
                    Pose3::from_translation(Vec3::new(12., 4., 3.)),
                    Vec3::ONE * 0.5,
                    dynamic,
                )
                .unwrap()
                .0
                .key();
        }
        if tick == 160 {
            world.shift_origin(Vec3::X * 1.25).unwrap();
            feet += -Vec3::X * 1.25;
        }
        if tick % 7 == 0 {
            let id = world.body_id(keys[(tick * 5) % keys.len()]).unwrap();
            let point = world.pose(id).unwrap().translation + Vec3::new(0.2, 0.4, -0.3);
            world
                .impulse_at(id, Vec3::new(0.1, 0.75, 0.2), point)
                .unwrap();
        }
        if (80..170).contains(&tick) {
            for (i, &key) in columns.iter().enumerate() {
                let impulse = if i < columns.len() / 2 {
                    Vec3::X * 0.12
                } else {
                    Vec3::new(0.096, 0., 0.072)
                };
                world.impulse(world.body_id(key).unwrap(), impulse).unwrap();
            }
        }
        if (100..135).contains(&tick) {
            for (i, &key) in pile.iter().enumerate() {
                let id = world.body_id(key).unwrap();
                let point = world.pose(id).unwrap().translation + Vec3::Y * 0.25;
                let x = if i % 2 == 0 { 0.096 } else { -0.096 };
                let z = if (i / 8) % 2 == 0 { 0.072 } else { -0.072 };
                world.impulse_at(id, Vec3::new(x, 0., z), point).unwrap();
            }
        }
        world.step().unwrap();
        if tick == TICKS / 2 - 1 {
            at_checkpoint(&mut world);
        }
        let step = motor.resolve(&world, feet, Vec3::new(0.05, -0.02, 0.), Bodies::Fixed);
        assert!(step.ground.is_some());
        feet += step.translation;
        world.rays(&rays, &mut hits).unwrap();
        let mut result = world.state_hash();
        for v in feet.to_array() {
            result = result.rotate_left(9) ^ u64::from(v.to_bits());
        }
        result ^= u64::from(step.hit_ceiling) | u64::from(step.sliding) << 1;
        for hit in hits.into_iter().chain([step.ground]) {
            let hit = hit.expect("ground below every ray");
            result = result.rotate_left(7) ^ hit.collider.body().key().serial();
            for x in [
                hit.fraction,
                hit.normal.x(),
                hit.normal.y(),
                hit.normal.z(),
                hit.point.x(),
                hit.point.y(),
                hit.point.z(),
            ] {
                result = result.rotate_left(11) ^ u64::from(x.to_bits());
            }
        }
        result
    })
}

pub fn digest(ticks: &[u64]) -> u64 {
    ticks
        .iter()
        .fold(0u64, |hash, &v| hash.rotate_left(17).wrapping_add(v))
}
