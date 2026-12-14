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
