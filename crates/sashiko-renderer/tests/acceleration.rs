//! Real-device acceptance. The same ray observes each scene generation.
#![cfg(any(feature = "vulkan", all(feature = "d3d12", windows)))]
use sashiko_renderer::{
    acceleration::*,
    core::{
        capacity::{Preparation, WorkingSet},
        graph::*,
        program::*,
        runtime::*,
    },
    ddgi::*,
    material::Materials,
    mesh::{ComputeSkinProgram, JointWeights, MeshCapacity, MeshData, Meshes},
    pbr::{PbrVertex, Transform},
    pipeline::SceneInput,
};
use std::{
    num::NonZeroUsize,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[cfg(feature = "memory-profiling")]
use sashiko_renderer::core::measurement::CountingAllocator;
#[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
use sashiko_renderer::core::measurement::{NativeEvent, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static ALLOC: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);

fn intersection(scene: &RayTracingSceneView) -> Result<ManagedProgram> {
    let desc = ComputeProgramDescriptor {
        entry: "main",
        workgroup_size: [1; 3],
        bindings: &[BindingLayout {
            group: 0,
            binding: 0,
            kind: BindingType::StorageWrite,
            min_size: 16,
            stages: ShaderStages::COMPUTE,
        }],
        dispatch: DispatchContract {
            workgroups: DispatchWorkgroups::Fixed([1; 3]),
            bytes: &[16],
        },
        shaders: ShaderBinaries::both(
            include_bytes!("../shaders/ddgi/as-intersect.spv").as_slice(),
            include_bytes!("../shaders/ddgi/as-intersect.dxil").as_slice(),
        ),
    };
    // SAFETY: One invocation writes exactly one vec4 at binding zero.
    Ok(unsafe { ManagedProgram::from_trusted_ray_query_descriptor(desc, scene.binding())? })
}
fn trace(g: &mut Graph, p: &ManagedProgram) -> Result<PassHandle> {
    let output = g.buffer("hit", BufferDesc { size: 16 })?;
    g.dispatch(
        "trace",
        p,
        &[Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer: output,
                offset: 0,
                size: 16,
            },
        }],
    )?;
    Ok(g.readback_buffer("hit result", output, 0, 16)?)
}
fn run(format: ShaderFormat) -> Result<()> {
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 4,
        retired_mesh_versions: 2,
    })?;
    let vertex = |p| PbrVertex::new(p, [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap();
    let tri = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let mut vertices = Vec::new();
    for i in 0..4096 {
        vertices.extend(
            tri.map(|[x, y, z]| vertex([x + 2. * (i % 64) as f32, y + 2. * (i / 64) as f32, z])),
        );
    }
    let indices = (0..vertices.len() as u32).collect::<Vec<_>>();
    let a = meshes.create(MeshData::pbr(&vertices, &indices)?)?;
    let b = meshes.create(MeshData::pbr(&tri.map(vertex), &[0, 1, 2])?)?;
    let shader = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/shaders")
        .join(format.asset_directory())
        .join(format!("skin.comp.{}", format.extension()));
    let kernel = ComputeSkinProgram::import(format, &std::fs::read(shader)?)?;
    let skin = MeshData::skinned_pbr(
        &tri.map(vertex),
        &[0, 1, 2],
        1,
        &[JointWeights {
            joints: [0; 4],
            weights: [1., 0., 0., 0.],
        }; 3],
    )?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    skin.prepare_compute_skin(&kernel)?
        .reserve_pose(&mut prep)?;
    let c = meshes.create(skin.with_compute_skin(&kernel)?)?;
    let pose = meshes.create_pose(c)?;
    meshes.reserve(&mut prep)?;
    let volume = DdgiVolume::new([-1.; 3], [2.; 3], [2; 3])?;
    let placement = DdgiPlacement::fixed(volume, &[tri])?;
    let records = 4098;
    let sizes = [
        128,
        8,
        16,
        64,
        records * 32,
        placement.initial_data().len() as u64,
        FRAME_BYTES,
        volume.ray_bytes(),
        volume.atlas_bytes(),
    ];
    for size in sizes {
        prep.reserve_buffer(BufferDesc { size }, 3)?;
    }
    let limits = RuntimeLimits {
        resource_capacity: 128,
        ..Default::default()
    };
    let mut rt = match format {
        #[cfg(feature = "vulkan")]
        ShaderFormat::SpirV => {
            Runtime::try_new_vulkan_ray_query(VulkanConfig::default(), limits, prep.working_set())?
                .ok_or("hardware Vulkan ray query required")?
        }
        #[cfg(all(windows, feature = "d3d12"))]
        ShaderFormat::Dxil => Runtime::new(
            RuntimeConfig::D3D12(D3D12Config {
                buffer_count: 64,
                max_buffer_bytes: 1 << 22,
                upload_bytes: 1 << 22,
                readback_bytes: 1 << 20,
                ..Default::default()
            }),
            limits,
            prep.working_set(),
        )?,
        _ => unreachable!(),
    };
    #[cfg(feature = "vulkan")]
    let vm = rt.as_vulkan().map(|r| r.validation_monitor());
    #[cfg(all(feature = "d3d12", windows))]
    let dm = rt.as_d3d12().map(|r| r.validation_monitor());
    let mut pool = GraphPool::new(limits.graph, 3)?;
    let timeout = Duration::from_secs(15);
    let upload = meshes.prepare_gpu(&mut rt, &mut pool)?.unwrap();
    rt.wait_for_frame(upload, timeout)?
        .ok_or("mesh upload timeout")?;
    let layouts = [
        meshes.ray_layout(a, false)?,
        meshes.ray_layout(b, false)?,
        meshes.ray_layout(c, true)?,
    ];
    let classes = layouts.map(|layout| GeometryClass { layout, slots: 4 });
    let compact = (1..=32)
        .map(|i| CompactionClass {
            bytes: i * 8192,
            slots: 1,
        })
        .collect::<Vec<_>>();
    let mut manager = AccelerationStructureManager::prepare(
        &rt,
        AccelerationStructureConfig {
            pool: PoolConfig {
                geometries: &classes,
                compact: &compact,
                instances: 2,
                scenes: 6,
                hit_records: (records as u32).try_into()?,
                max_bytes: 64 << 20,
            },
            meshes: 3,
            budget: BuildBudget {
                blas_builds: 1,
                triangles: 4096,
                copies: 1,
            },
        },
    )?
    .ok_or("hardware RT required")?;
    let s = &mut manager.scene;
    let high = s.register(Geometry {
        mesh: a,
        lod: 0,
        pose: None,
    })?;
    let low = s.register(Geometry {
        mesh: b,
        lod: 1,
        pose: None,
    })?;
    let animated = Geometry {
        mesh: c,
        lod: 0,
        pose: Some(pose),
    };
    let skinned = s.register(animated)?;
    let mut p = Placement::new(high, 0);
    let id = s.add(p)?;
    let mut g = pool.begin()?;
    let first = manager.record(&mut g, &meshes, [0.; 3])?.unwrap();
    let mut query = intersection(&first)?;
    // A view that has not reached the queue is local to the producing graph.
    assert!(trace(&mut pool.begin()?, &query).is_err());
    assert!(PreparedDdgi::new(first.binding(), &placement, 1).is_err());
    let mut gi = PreparedDdgi::new_managed(&first, &placement, 1)?;
    let surfaces = DdgiSurfaces::new(&layouts, (records as u32).try_into()?)?;
    for compute in [
        std::slice::from_ref(&query),
        gi.programs(),
        surfaces.programs(),
    ] {
        prep.add_working_set(WorkingSet {
            compute,
            ..Default::default()
        })?;
    }
    rt.prepare_working_set(prep.working_set())?;
    let key = surfaces.register(&mut rt)?;
    let materials = Materials::default();
    let mut surface = vec![[0; 32]; records as usize];
    for row in &mut surface {
        for (i, v) in [0f32, 0., 1., 0., 0.6, 0.4, 0.2, 0.]
            .into_iter()
            .enumerate()
        {
            row[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    let world = rt.refresh_buffer(key)?;
    let (table, reset) = surfaces.bind(
        &mut g,
        &mut manager,
        &mut gi,
        &world,
        &surface,
        SceneInput::new(&meshes, &materials, &[]),
    )?;
    assert!(reset);
    let mut make = |size| g.buffer("DDGI", BufferDesc { size });
    let buffers = DdgiBuffers {
        world: table,
        placement: make(sizes[5])?,
        frame: make(sizes[6])?,
        rays: make(sizes[7])?,
        atlas: make(sizes[8])?,
    };
    g.upload_buffer("placement", buffers.placement, 0, placement.initial_data())?;
    g.upload_buffer("clear", buffers.atlas, 0, &vec![0; sizes[8] as usize])?;
    gi.update(
        &mut g,
        buffers,
        DdgiLighting::from_panels(0, 123, [1.; 3], &[]),
    )?;
    let atlas = g.readback_buffer("check atlas", buffers.atlas, 0, sizes[8])?;
    let hit = trace(&mut g, &query)?;
    let plan = g.compile()?;
    let receipt = rt.submit(&plan)?;
    manager.accept(&receipt)?;
    let mut end = rt
        .wait_for_frame(receipt.id(), timeout)?
        .ok_or("first timeout")?;
    manager.retire(&mut end)?;
    let mut result = [0; 16];
    end.readback_into(hit, &mut result)?;
    assert_eq!(f32::from_le_bytes(result[..4].try_into()?), 10.);
    let mut light = vec![0; sizes[8] as usize];
    end.readback_into(atlas, &mut light)?;
    assert!(light.iter().any(|&b| b != 0));
    rt.delete(receipt.export_buffer(buffers.placement)?.key())?;
    assert!(rt.submit(&plan).is_err());
    drop((first, receipt, plan, end, world));
    let mut extra = None;
    let mut elapsed = [0.; 64];
    for step in 0..76 {
        let start = Instant::now();
        #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
        let before = Snapshot::now();
        match step {
            0 => {}
            1 => p.transform[2][3] = 1.,
            2 => {
                p = Placement::new(low, 4096);
                let mut q = Placement::new(skinned, 4097);
                q.transform[0][3] = 100.;
                extra = Some(manager.scene.add(q)?);
            }
            4 => {
                manager.scene.remove(extra.take().unwrap())?;
                p = Placement::new(skinned, 4097);
            }
            6 => p = Placement::new(high, 0),
            7 => p = Placement::new(skinned, 4097),
            8 => {
                // Force a fresh build of the same pose to compare against refit.
                manager.scene.update(id, Placement::new(low, 4096))?;
                manager.scene.unregister(skinned)?;
                p = Placement::new(manager.scene.register(animated)?, 4097);
            }
            9 => {
                surface[4097][16..20].copy_from_slice(&0.9f32.to_le_bytes());
                manager.scene.invalidate();
            }
            _ => {}
        }
        manager.scene.update(id, p)?;
        if step >= 5 && step != 9 {
            meshes.set_joint_transforms(
                pose,
                &[Transform::new([
                    [1., 0., 0., 0.],
                    [0., 1., 0., 0.],
                    [0., 0., 1., 2.],
                ])?],
            )?;
        }
        if step == 1 {
            let mut abandoned = pool.begin()?;
            manager.record(&mut abandoned, &meshes, [0.; 3])?;
            manager.cancel();
        }
        let mut g = pool.begin()?;
        let view = manager.record(&mut g, &meshes, [0.; 3])?.unwrap();
        query.set_ray_query_scene(&view.binding())?;
        let check_material = if step == 9 {
            let world = rt.refresh_buffer(key)?;
            let (table, reset) = surfaces.bind(
                &mut g,
                &mut manager,
                &mut gi,
                &world,
                &surface,
                SceneInput::new(&meshes, &materials, &[]),
            )?;
            assert!(reset);
            Some(g.readback_buffer("refreshed material", table, 4097 * 32, 32)?)
        } else {
            None
        };
        let pass = trace(&mut g, &query)?;
        let receipt = rt.submit(&g.compile()?)?;
        manager.accept(&receipt)?;
        let mut end = rt
            .wait_for_frame(receipt.id(), timeout)?
            .ok_or("trace timeout")?;
        manager.retire(&mut end)?;
        if let Some(pass) = check_material {
            let mut actual = [0; 32];
            end.readback_into(pass, &mut actual)?;
            assert_eq!(actual, surface[4097]);
        }
        end.readback_into(pass, &mut result)?;
        let t = f32::from_le_bytes(result[..4].try_into()?);
        let offset = f32::from_le_bytes(result[4..8].try_into()?);
        let expected = match step {
            0 | 6 => (10., 0.),
            1 | 2 => (9., 0.),
            3 => (10., 4096.),
            4 => (10., 4097.),
            _ => (8., 4097.),
        };
        assert_eq!((t, offset), expected, "step {step}");
        drop((end, receipt, view));
        let stats = manager.stats();
        if step < 8 {
            println!("{format:?} frame {step} {stats:?}")
        }
        match step {
            0 => assert_eq!(stats.tlas_updates, stats.compactions),
            1 => assert_eq!(stats.tlas_updates, 1),
            2 => assert_eq!(stats.deferred, 1),
            3 | 4 => assert_eq!(stats.tlas_builds, 1),
            8 => assert_eq!((stats.blas_builds, stats.refits), (1, 0)),
            9 => assert_eq!(stats.blas_builds + stats.refits, 0),
            5 | 7.. => assert_eq!(stats.refits, 1),
            _ => {}
        }
        if step >= 12 {
            elapsed[step - 12] = start.elapsed().as_secs_f64() * 1e6;
            #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
            {
                let delta = Snapshot::now().since(before);
                assert!(
                    !delta.overflowed
                        && delta.rust.iter().all(|e| e.calls == 0)
                        && delta.native[..NativeEvent::Reset as usize]
                            .iter()
                            .all(|&n| n == 0),
                    "{delta:?}"
                );
            }
        }
    }
    elapsed.sort_by(f64::total_cmp);
    println!(
        "{format:?} refit + TLAS + trace + wait p50/p95/p99 us {:.2}/{:.2}/{:.2}",
        elapsed[31], elapsed[60], elapsed[63]
    );
    // Two accepted submissions with no intervening frame wait. Both TLASes
    // must retain their own placements while sharing the compacted BLAS.
    let mut receipts = Vec::new();
    let mut second = Placement::new(high, 0);
    second.transform[0][3] = 50.;
    let duplicate = manager.scene.add(second)?;
    for z in [3., 4.] {
        let mut p = Placement::new(high, 0);
        p.transform[2][3] = z;
        manager.scene.update(id, p)?;
        let mut graph = pool.begin()?;
        let view = manager.record(&mut graph, &meshes, [0.; 3])?.unwrap();
        query.set_ray_query_scene(&view.binding())?;
        let hit = trace(&mut graph, &query)?;
        let receipt = rt.submit(&graph.compile()?)?;
        manager.accept(&receipt)?;
        assert_eq!(manager.stats().blas_builds, 0);
        receipts.push((receipt, hit, 10. - z));
    }
    manager.scene.remove(duplicate)?;
    manager.scene.remove(id)?;
    manager.scene.unregister(high)?;
    for (receipt, hit, expected) in receipts {
        let mut frame = rt
            .wait_for_frame(receipt.id(), timeout)?
            .ok_or("overlap timeout")?;
        manager.retire(&mut frame)?;
        frame.readback_into(hit, &mut result)?;
        assert_eq!(f32::from_le_bytes(result[..4].try_into()?), expected);
    }
    let mut graph = pool.begin()?;
    let view = manager.record(&mut graph, &meshes, [0.; 3])?.unwrap();
    query.set_ray_query_scene(&view.binding())?;
    let miss = trace(&mut graph, &query)?;
    let receipt = rt.submit(&graph.compile()?)?;
    manager.accept(&receipt)?;
    let mut frame = rt
        .wait_for_frame(receipt.id(), timeout)?
        .ok_or("empty scene timeout")?;
    manager.retire(&mut frame)?;
    frame.readback_into(miss, &mut result)?;
    assert_eq!(f32::from_le_bytes(result[..4].try_into()?), -1.);
    drop((view, frame, receipt, gi));
    rt.delete(key)?;
    meshes.release_gpu(&mut rt)?;
    drop((manager, query, rt));
    #[cfg(feature = "vulkan")]
    if let Some(m) = vm {
        assert!(m.report().is_clean(), "{:?}", m.report())
    }
    #[cfg(all(feature = "d3d12", windows))]
    if let Some(m) = dm {
        assert!(m.snapshot().is_clean(), "{:?}", m.snapshot())
    }
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "Vulkan ray query hardware required"]
fn vulkan_acceleration() -> Result<()> {
    run(ShaderFormat::SpirV)
}
#[cfg(all(feature = "d3d12", windows))]
#[test]
#[ignore = "DXR hardware required"]
fn dxr_acceleration() -> Result<()> {
    run(ShaderFormat::Dxil)
}
