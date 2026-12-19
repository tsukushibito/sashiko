//! Explicit native acceptance. Missing devices and validation layers are errors.
#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]

use sashiko_math::{Aabb3, Pose3, Rotation3, Vec3};
use sashiko_physics::{
    Backend, BatchConfig, BatchError, Bodies, BodyKind, Determinism, GpuApi, IndependentBox, Limit,
    PhysicsBatch, PhysicsError, PhysicsWorld, RayQuery,
};
#[cfg(feature = "memory-profiling")]
use sashiko_renderer_core::measurement::{CountingAllocator, Snapshot};
use std::time::Duration;

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOCATOR: CountingAllocator<std::alloc::System> =
    CountingAllocator::new(std::alloc::System);

const WAIT: Duration = Duration::from_secs(15);
const COUNT: usize = 4097;

fn boxes() -> Vec<IndependentBox> {
    (0..COUNT)
        .map(|i| {
            let body = Aabb3::from_center_half_extents(
                Vec3::new(0.13, (i % 128) as f32 * 0.02 + 0.1, 0.),
                Vec3::ONE * 0.05,
            );
            let room = Aabb3::from_center_half_extents(Vec3::Y * 2., Vec3::new(7., 2., 2.));
            let velocity = Vec3::new(
                (i % 11) as f32 * 0.07 - 0.22,
                (i % 7) as f32 * 0.01 - 0.1,
                0.04,
            );
            IndependentBox::new(
                body,
                room,
                velocity,
                -9.81 / 3600.,
                (i % 9) as f32 / 8.,
                0.15,
            )
            .unwrap()
        })
        .collect()
}

fn scene() -> (PhysicsWorld, Vec<RayQuery>) {
    let mut w = PhysicsWorld::new(-Vec3::Y * 9.81, 1. / 60.);
    w.add_static_mesh(
        Pose3::IDENTITY,
        &[
            Vec3::new(-30., 0., -10.),
            Vec3::new(30., 0., -10.),
            Vec3::new(30., 0., 10.),
            Vec3::new(-30., 0., 10.),
        ],
        &[[0, 2, 1], [0, 3, 2]],
    )
    .unwrap();
    let q = Rotation3::from_axis_angle(Vec3::Z, 0.35).unwrap();
    for i in 0..32 {
        w.add_box(
            Pose3::new(Vec3::new(i as f32 - 16., 2., 0.), q),
            Vec3::new(0.35, 0.42, 1.),
            BodyKind::Dynamic {
                lock_rotation: false,
            },
        )
        .unwrap();
    }
    w.synchronize();
    let queries = (0..COUNT)
        .map(|i| RayQuery {
            origin: Vec3::new(
                (i % 97) as f32 * 0.53 - 25.,
                6.,
                (i % 5) as f32 * 0.62 - 1.1,
            ),
            delta: Vec3::new(0.123, -8., 0.),
            bodies: [Bodies::All, Bodies::Fixed, Bodies::Dynamic][i % 3],
        })
        .collect();
    (w, queries)
}

fn monitor(_batch: &PhysicsBatch) -> impl FnOnce() + use<> {
    #[cfg(all(feature = "development-validation", feature = "vulkan"))]
    let vk = _batch.vulkan_monitor();
    #[cfg(all(feature = "development-validation", windows, feature = "d3d12"))]
    let dx = _batch.d3d12_monitor();
    move || {
        #[cfg(all(feature = "development-validation", feature = "vulkan"))]
        if let Some(v) = vk {
            let r = v.report();
            println!(
                "Vulkan core={:?} sync={:?} warnings={} errors={}",
                r.core_validation, r.synchronization_validation, r.warnings, r.errors
            );
            assert!(
                r.is_clean()
                    && r.core_validation == Some(true)
                    && r.synchronization_validation == Some(true),
                "{r:?}"
            );
        }
        #[cfg(all(feature = "development-validation", windows, feature = "d3d12"))]
        if let Some(v) = dx {
            let r = v.snapshot();
            println!(
                "D3D12 debug={} GBV={} warnings={} errors={}",
                r.debug_layer_enabled, r.gpu_based_validation_enabled, r.warnings, r.errors
            );
            assert!(
                r.is_clean()
                    && r.debug_layer_enabled
                    && r.gpu_based_validation_enabled
                    && r.teardown_checked,
                "{r:?}"
            );
        }
    }
}

fn memory(_batch: &PhysicsBatch) -> Result<(), BatchError> {
    #[cfg(all(feature = "memory-profiling", feature = "vulkan"))]
    if let Some(m) = _batch.vulkan_memory()? {
        println!(
            "{:?} VMA alloc={} block={} device-local={:?}",
            _batch.config().backend,
            m.vma_allocation_bytes,
            m.vma_block_bytes,
            m.process_usage_bytes
        );
    }
    #[cfg(all(feature = "memory-profiling", windows, feature = "d3d12"))]
    if let Some(m) = _batch.d3d12_memory()? {
        let c = m.committed.unwrap();
        assert!(!c.overflowed);
        println!(
            "{:?} committed={} upload={} readback={} device-local={:?}",
            _batch.config().backend,
            c.default_heap.allocation_bytes,
            c.upload_heap.allocation_bytes,
            c.readback_heap.allocation_bytes,
            m.process_local.map(|m| m.current_usage_bytes)
        );
    }
    Ok(())
}

fn measure(
    batch: &mut PhysicsBatch,
    w: &PhysicsWorld,
    queries: &[RayQuery],
) -> Result<Vec<IndependentBox>, BatchError> {
    let mut effects = boxes();
    let mut got = vec![None; COUNT];
    let mut run = |batch: &mut PhysicsBatch, n: usize| -> Result<(), BatchError> {
        let hybrid = matches!(batch.config().backend, Backend::Hybrid(_));
        if hybrid {
            let mut ticket = batch.advance(&mut effects[..n])?;
            w.rays(&queries[..n], &mut got)?;
            assert!(ticket.finish(WAIT)?);
        } else {
            assert!(batch.advance(&mut effects[..n])?.finish(WAIT)?);
            assert!(batch.rays(w, &queries[..n], &mut got)?.finish(WAIT)?);
        }
        std::hint::black_box((&effects, &got));
        Ok(())
    };
    for _ in 0..12 {
        run(batch, COUNT)?;
    }
    memory(batch)?;
    let mut ticks = [Duration::ZERO; 60];
    #[cfg(feature = "memory-profiling")]
    let start = Snapshot::now();
    for (t, d) in ticks.iter_mut().enumerate() {
        let clock = std::time::Instant::now();
        run(batch, COUNT - t % 3)?;
        *d = clock.elapsed();
    }
    #[cfg(feature = "memory-profiling")]
    {
        let cost = Snapshot::now().since(start);
        println!(
            "{:?} rust={:?} host={:?} native={:?}",
            batch.config().backend,
            cost.rust.map(|e| e.calls),
            cost.vma_host.map(|e| e.calls),
            cost.native
        );
        assert!(cost.is_allocation_free(), "{cost:?}");
    }
    ticks.sort_unstable();
    println!(
        "{:?} median={:?} p95={:?}",
        batch.config().backend,
        ticks[30],
        ticks[56]
    );
    memory(batch)?;
    Ok(effects)
}

fn verify(api: GpuApi) -> Result<(), BatchError> {
    let config = BatchConfig {
        backend: Backend::Gpu(api),
        capacity: COUNT,
        determinism: Determinism::None,
    };
    let mut gpu = PhysicsBatch::prepare(config)?;
    assert_eq!(gpu.config(), config);
    let mut cpu = PhysicsBatch::prepare(BatchConfig {
        backend: Backend::Cpu,
        ..config
    })?;
    let (mut w, queries) = scene();
    let mut effects = boxes();
    let mut reference = effects.clone();
    let mut expected = vec![None; COUNT];
    let mut got = vec![None; COUNT];
    let check = monitor(&gpu);
    let original = w.state_hash();
    let cross = PhysicsWorld::prepare(sashiko_physics::PhysicsConfig {
        determinism: Determinism::CrossPlatform,
        ..Default::default()
    })?;
    assert!(matches!(
        gpu.rays(&cross, &queries, &mut got),
        Err(BatchError::UnsupportedDeterminism)
    ));
    let mut local = PhysicsBatch::prepare(BatchConfig {
        capacity: COUNT,
        ..Default::default()
    })?;
    assert!(local.rays(&w, &queries, &mut got)?.finish(Duration::ZERO)?);
    assert!(matches!(
        local.reconfigure(Backend::Gpu(api), COUNT),
        Err(BatchError::UnsupportedDeterminism)
    ));
    assert_eq!(local.config().backend, Backend::Cpu);
    got.fill(None);
    // Dropping even a completed-on-device submission must not publish it.
    {
        let _ticket = gpu.advance(&mut effects)?;
    }
    assert_eq!(effects, reference);
    assert!(matches!(gpu.advance(&mut effects), Err(BatchError::Busy)));
    assert!(matches!(
        gpu.reconfigure(Backend::Cpu, COUNT),
        Err(BatchError::Busy)
    ));
    assert!(gpu.discard_pending(WAIT)?);
    assert!(matches!(
        gpu.reconfigure(config.backend, usize::MAX),
        Err(BatchError::Physics(PhysicsError::Capacity(Limit::Batch)))
    ));
    assert_eq!(gpu.config(), config);
    for n in [1, 63, 64, 65, 129, COUNT] {
        assert!(cpu.advance(&mut reference[..n])?.finish(Duration::ZERO)?);
        let mut ticket = gpu.advance(&mut effects[..n])?;
        if !ticket.finish(Duration::ZERO)? {
            assert!(ticket.finish(WAIT)?);
        }
        assert!(ticket.finish(Duration::ZERO)?);
        assert_eq!(effects, reference);
        w.rays(&queries[..n], &mut expected)?;
        assert!(gpu.rays(&w, &queries[..n], &mut got)?.finish(WAIT)?);
        for (i, (a, b)) in expected.iter().zip(&got).enumerate() {
            assert_eq!(
                a.map(|x| x.collider),
                b.map(|x| x.collider),
                "ray {i}: {a:?} {b:?}"
            );
            if let (Some(a), Some(b)) = (a, b) {
                assert!(
                    (a.fraction - b.fraction).abs() < 2.0e-5
                        && (a.normal - b.normal).length() < 2.0e-5,
                    "ray {i}: {a:?} {b:?}"
                );
            }
        }
    }
    assert_eq!(w.state_hash(), original);
    let baseline = measure(&mut cpu, &w, &queries)?;
    assert_eq!(measure(&mut gpu, &w, &queries)?, baseline);
    // A non-planar fan at a lattice vertex. Exercise a shared vertex and
    // edge from both directions as well as a point just outside the mesh.
    let mut crease = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let center = Vec3::new(46., 3.123109, 190.);
    let points = [
        center,
        center + Vec3::new(2., 0.73, 0.),
        center + Vec3::new(0., -0.62, 2.),
        center + Vec3::new(-2., 0.19, 0.),
    ];
    crease.add_static_mesh(Pose3::IDENTITY, &points, &[[0, 2, 1], [0, 3, 2]])?;
    crease.synchronize();
    let probes = [(0., 4.), (0., -4.), (0.25, 4.), (-0.001, 4.)].map(|(z, h)| RayQuery {
        origin: center + Vec3::new(0., h, z),
        delta: Vec3::Y * (-h * 2.),
        bodies: Bodies::Fixed,
    });
    crease.rays(&probes, &mut expected)?;
    assert!(gpu.rays(&crease, &probes, &mut got)?.finish(WAIT)?);
    for result in [&expected, &got] {
        for (hit, drop) in result.iter().zip([0., 0., 0.0775]) {
            assert!((hit.unwrap().point.y() - (center.y() - drop)).abs() < 1e-5);
        }
        assert!(result[3].is_none());
    }
    // Exactly 4096 primitives fit. Crossing the limit must not issue a
    // truncated query or write even one output element.
    let mut large = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
    let triangle = [-Vec3::X, Vec3::Z, Vec3::X];
    large.add_static_mesh(Pose3::IDENTITY, &triangle, &vec![[0, 1, 2]; 4096])?;
    let test = [RayQuery {
        origin: Vec3::Y + Vec3::Z * 0.3,
        delta: -Vec3::Y * 2.,
        bodies: Bodies::All,
    }];
    assert!(gpu.rays(&large, &test, &mut got)?.finish(WAIT)?);
    assert!(got[0].is_some());
    large.add_box(Pose3::IDENTITY, Vec3::ONE, BodyKind::Fixed)?;
    let before = got[0];
    assert!(matches!(
        gpu.rays(&large, &test, &mut got),
        Err(BatchError::Physics(PhysicsError::Capacity(
            Limit::Primitives
        )))
    ));
    assert_eq!(got[0], before);
    gpu.reconfigure(Backend::Cpu, COUNT)?;
    check();
    gpu.reconfigure(Backend::Hybrid(api), COUNT)?;
    let check = monitor(&gpu);
    assert_eq!(measure(&mut gpu, &w, &queries)?, baseline);
    w.step()?;
    let state = w.state_hash();
    w.rays(&queries, &mut expected)?;
    assert!(gpu.rays(&w, &queries, &mut got)?.finish(Duration::ZERO)?);
    assert_eq!(expected, got);
    let mut control = effects.clone();
    for _ in 0..35 {
        assert!(cpu.advance(&mut control)?.finish(WAIT)?);
        assert!(gpu.advance(&mut effects)?.finish(WAIT)?);
        assert_eq!(effects, control);
    }
    assert_eq!(w.state_hash(), state);
    gpu.reconfigure(Backend::Cpu, COUNT)?;
    check();
    assert!(gpu.advance(&mut effects)?.finish(Duration::ZERO)?);
    assert!(cpu.advance(&mut control)?.finish(Duration::ZERO)?);
    assert_eq!(effects, control);

    // A bit-exact stream can migrate in either direction. Float queries
    // explicitly reject that guarantee even on a prepared device.
    let mut exact = PhysicsBatch::prepare(BatchConfig {
        backend: Backend::Cpu,
        determinism: Determinism::CrossBackend,
        ..config
    })?;
    exact.reconfigure(Backend::Gpu(api), COUNT)?;
    let check = monitor(&exact);
    assert!(matches!(
        exact.rays(&w, &queries, &mut got),
        Err(BatchError::UnsupportedDeterminism)
    ));
    let mut switched = boxes();
    let mut serial = switched.clone();
    for tick in 0..100 {
        if tick == 53 {
            exact.reconfigure(Backend::Cpu, COUNT)?;
        }
        assert!(exact.advance(&mut switched)?.finish(WAIT)?);
        assert!(cpu.advance(&mut serial)?.finish(WAIT)?);
        assert_eq!(switched, serial);
    }
    check();
    Ok(())
}

#[test]
#[ignore = "requires a native compute device"]
fn auto_places_only_effects_on_the_device() -> Result<(), BatchError> {
    let mut batch = PhysicsBatch::prepare(BatchConfig {
        backend: Backend::Auto,
        capacity: COUNT,
        determinism: Determinism::CrossPlatform,
    })?;
    assert!(
        matches!(batch.config().backend, Backend::Hybrid(_)),
        "{:?}",
        batch.fallback_reason()
    );
    let check = monitor(&batch);
    let (world, queries) = scene();
    let mut hits = vec![None; COUNT];
    assert!(
        batch
            .rays(&world, &queries, &mut hits)?
            .finish(Duration::ZERO)?
    );
    for (q, hit) in queries.iter().zip(&hits) {
        assert_eq!(*hit, world.ray(q.origin, q.delta, q.bodies));
    }
    let mut effects = boxes();
    assert!(batch.advance(&mut effects)?.finish(WAIT)?);
    batch.reconfigure(Backend::Cpu, COUNT)?;
    check();
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan 1.3"]
fn vulkan_batches() -> Result<(), BatchError> {
    verify(GpuApi::Vulkan)
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_batches() -> Result<(), BatchError> {
    verify(GpuApi::D3D12)
}
