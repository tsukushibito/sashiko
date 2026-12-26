//! Fixed workload for comparing CPU recording with end-to-end frame time.
use super::*;

fn measure(format: ShaderFormat) -> Result<()> {
    const N: u32 = 4096;
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let vertex = |p| PbrVertex::new(p, [0., 0., 1.], [1., 0., 0., 1.], [0.; 2]).unwrap();
    let tri = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let mesh = meshes.create(MeshData::surface(&tri.map(vertex), &[0, 1, 2])?)?;
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    meshes.reserve(&mut prep)?;
    prep.reserve_buffer(
        BufferDesc {
            size: u64::from(N) * 64,
        },
        2,
    )?;
    prep.reserve_buffer(BufferDesc { size: 16 }, 2)?;
    let limits = RuntimeLimits::default();
    let mut rt = runtime(format, limits, &prep)?;
    #[cfg(feature = "vulkan")]
    let vm = rt.as_vulkan().map(|r| r.validation_monitor());
    #[cfg(all(feature = "d3d12", windows))]
    let dm = rt.as_d3d12().map(|r| r.validation_monitor());
    let mut pool = GraphPool::new(limits.graph, 3)?;
    let timeout = Duration::from_secs(15);
    let upload = meshes.prepare_gpu(&mut rt, &mut pool)?.unwrap();
    rt.wait_for_frame(upload, timeout)?
        .ok_or("mesh upload timeout")?;
    let class = GeometryClass {
        layout: meshes.ray_layout(mesh, false)?,
        slots: 1,
    };
    let mut manager = AccelerationStructureManager::prepare(
        &rt,
        AccelerationStructureConfig {
            pool: PoolConfig {
                geometries: &[class],
                compact: &[],
                instances: N,
                scenes: 2,
                hit_records: 1.try_into()?,
                max_bytes: 64 << 20,
            },
            meshes: 1,
            budget: BuildBudget {
                blas_builds: 1,
                triangles: 1,
                copies: 0,
            },
        },
    )?
    .ok_or("hardware RT required")?;
    let shared = manager.scene.register(
        &meshes,
        Geometry {
            mesh,
            lod: 0,
            pose: None,
        },
    )?;
    let mut moving = Placement::new(shared, 0);
    let id = manager.scene.add(moving)?;
    for i in 1..N {
        let mut p = moving;
        p.transform[0][3] = 2. * (i % 64) as f32;
        p.transform[1][3] = 2. * (i / 64) as f32;
        manager.scene.add(p)?;
    }
    let mut timings = timing::Timings::new();
    let mut query: Option<ManagedProgram> = None;
    for (step, enable, sample) in timings.iter() {
        if enable {
            rt.set_profiling(true)?;
        }
        #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
        let before = Snapshot::now();
        let start = Instant::now();
        moving.transform[2][3] = (step % 2) as f32;
        manager.scene.update(id, moving)?;
        let mut g = pool.begin()?;
        let view = manager.record(&mut g, meshes.streams(), [0.; 3])?.unwrap();
        sample.record = start.elapsed();
        let program = match &mut query {
            Some(p) => {
                p.set_ray_query_scene(&view.binding())?;
                p
            }
            None => {
                let p = query.insert(intersection(&view)?);
                rt.prepare_working_set(WorkingSet {
                    compute: std::slice::from_ref(p),
                    ..prep.working_set()
                })?;
                p
            }
        };
        let hit = trace(&mut g, program)?;
        let (receipt, mut end) = sample.submit(g, &mut rt, &mut manager)?;
        let mut result = [0; 16];
        end.readback_into(hit, &mut result)?;
        assert_eq!(
            f32::from_le_bytes(result[..4].try_into()?),
            10. - moving.transform[2][3]
        );
        assert_eq!(manager.stats().instances, N as usize);
        sample.frame = start.elapsed();
        assert_eq!(manager.stats().tlas_updates, usize::from(step != 0));
        drop((receipt, end, view));
        #[cfg(all(feature = "memory-profiling", not(feature = "development-validation")))]
        if step >= 12 {
            check_allocations(before);
        }
    }
    timings.report(format, "4096");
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
fn vulkan_scale() -> Result<()> {
    measure(ShaderFormat::SpirV)
}
#[cfg(all(feature = "d3d12", windows))]
#[test]
#[ignore = "DXR hardware required"]
fn dxr_scale() -> Result<()> {
    measure(ShaderFormat::Dxil)
}
