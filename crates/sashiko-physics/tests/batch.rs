use sashiko_math::{Aabb3, Vec3};
use sashiko_physics::{
    Backend, BatchConfig, BatchError, Bodies, Determinism, GpuApi, IndependentBox, Limit,
    PhysicsBatch, PhysicsConfig, PhysicsError, PhysicsWorld, RayQuery,
};
use std::time::Duration;

fn body(v: Vec3) -> IndependentBox {
    let body = Aabb3::from_center_half_extents(Vec3::ZERO, Vec3::ONE * 0.5);
    let room = Aabb3::from_center_half_extents(Vec3::ZERO, Vec3::ONE * 1.5);
    IndependentBox::new(body, room, v, -0.25, 0.5, 0.25).unwrap()
}

#[test]
fn independent_motion_handles_multi_face_impacts_and_exact_rounding() {
    let mut boxes = [
        body(Vec3::new(1., -1., 0.5)),
        body(Vec3::new(-64., 0., 64.)),
    ];
    let mut batch = PhysicsBatch::prepare(BatchConfig {
        determinism: Determinism::CrossBackend,
        capacity: 2,
        ..Default::default()
    })
    .unwrap();
    assert!(
        batch
            .advance(&mut boxes)
            .unwrap()
            .finish(Duration::ZERO)
            .unwrap()
    );
    assert_eq!(boxes[0].center(), Vec3::new(1., -1., 0.5));
    assert_eq!(
        boxes[0].velocity_per_tick(),
        Vec3::new(-0.375, 0.625, 0.375)
    );
    assert_eq!(boxes[0].impact_faces(), 0b000110);
    assert_eq!(boxes[1].impact_faces(), 0b100001);
    assert_eq!(boxes[1].velocity_per_tick(), Vec3::new(32., -0.25, -32.));
    let saved = boxes;
    assert!(matches!(
        batch.reconfigure(Backend::Auto, 0),
        Err(BatchError::Physics(PhysicsError::InvalidParameter))
    ));
    assert_eq!(batch.config().capacity, 2);
    batch.reconfigure(Backend::Cpu, 1).unwrap();
    assert!(matches!(
        batch.advance(&mut boxes),
        Err(BatchError::Physics(PhysicsError::Capacity(Limit::Batch)))
    ));
    assert_eq!(boxes, saved);
    let w = PhysicsWorld::prepare(PhysicsConfig::default()).unwrap();
    let q = RayQuery {
        origin: Vec3::ZERO,
        delta: Vec3::X,
        bodies: Bodies::All,
    };
    assert!(matches!(
        batch.rays(&w, &[q], &mut [None]),
        Err(BatchError::UnsupportedDeterminism)
    ));
}

#[test]
fn quantization_rejects_out_of_domain_states() {
    let a = Aabb3::from_center_half_extents(Vec3::ZERO, Vec3::ONE * 0.5);
    let room = Aabb3::from_center_half_extents(Vec3::ZERO, Vec3::ONE * 2.);
    for v in [65., f32::INFINITY, f32::NAN] {
        assert!(IndependentBox::new(a, room, Vec3::X * v, 0., 0., 1.).is_err());
    }
    assert!(IndependentBox::new(room, a, Vec3::ZERO, 0., 0., 1.).is_err());
    let outside = Aabb3::from_center_half_extents(Vec3::X * 12., Vec3::ONE);
    assert!(IndependentBox::new(outside, room, Vec3::ZERO, 0., 0., 1.).is_err());
    let mut boxes = [body(Vec3::X * (0.5 / 65536.))];
    let mut batch = PhysicsBatch::prepare(BatchConfig::default()).unwrap();
    assert!(
        batch
            .advance(&mut boxes)
            .unwrap()
            .finish(Duration::ZERO)
            .unwrap()
    );
    assert_eq!(boxes[0].fixed_motion()[0][0], 1);
}

#[test]
fn a_missing_device_is_never_an_implicit_downgrade() {
    let mut batch = PhysicsBatch::prepare(BatchConfig::default()).unwrap();
    let attempted = batch.reconfigure(Backend::Gpu(GpuApi::Vulkan), usize::MAX);
    assert!(matches!(
        attempted,
        Err(BatchError::Unavailable(GpuApi::Vulkan)
            | BatchError::Physics(PhysicsError::Capacity(Limit::Batch)))
    ));
    assert_eq!(batch.config(), BatchConfig::default());
    #[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
    {
        batch.reconfigure(Backend::Auto, 64).unwrap();
        assert_eq!(batch.config().backend, Backend::Cpu);
        assert!(matches!(
            batch.fallback_reason(),
            Some(BatchError::Unavailable(_))
        ));
        assert!(matches!(
            batch.reconfigure(Backend::Hybrid(GpuApi::D3D12), 64),
            Err(BatchError::Unavailable(GpuApi::D3D12))
        ));
        assert!(batch.discard_pending(Duration::ZERO).unwrap());
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn cpu_workers_are_independent_of_the_order_of_completion() {
    let mut a = PhysicsBatch::prepare(BatchConfig::default()).unwrap();
    let mut b = PhysicsBatch::prepare(BatchConfig::default()).unwrap();
    b.set_workers(Some(
        sashiko_jobs::JobSystem::new(4.try_into().unwrap())
            .unwrap()
            .into(),
    ));
    let mut x: Vec<_> = (0..513)
        .map(|i| body(Vec3::new(i as f32 * 0.1 - 12., 0.03, 0.1)))
        .collect();
    let mut y = x.clone();
    for _ in 0..180 {
        assert!(a.advance(&mut x).unwrap().finish(Duration::ZERO).unwrap());
        assert!(b.advance(&mut y).unwrap().finish(Duration::ZERO).unwrap());
        assert_eq!(x, y);
    }
}
