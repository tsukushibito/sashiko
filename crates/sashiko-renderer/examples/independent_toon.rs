//! Standalone four-band Toon shading with two cameras and one material slot.
//! Pass the backend and an asset root containing only its reviewed toon.frag.
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "support/toon_pipeline.rs"]
mod toon_pipeline;
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "support/toon_program.rs"]
mod toon_program;
#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
#[path = "support/validation.rs"]
mod validation;

#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: sashiko_renderer::core::measurement::CountingAllocator<std::alloc::System> =
    sashiko_renderer::core::measurement::CountingAllocator::new(std::alloc::System);

#[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
fn main() -> sashiko_renderer::PipelineResult<()> {
    use sashiko_renderer::{
        camera::{Camera, Projection},
        core::{
            capacity::Preparation,
            graph::GraphPool,
            runtime::{Runtime, RuntimeConfig},
        },
        instance::{Geometry, Instance, MaterialTable},
        mesh::{MeshCapacity, MeshData, Meshes, unlit::Vertex},
        pipeline::{GeometryScene, ViewRenderer},
        view::{CameraView, IDENTITY, ViewId},
    };
    use std::{num::NonZeroUsize, time::Duration};
    use toon_pipeline::{ToonMaterial, ToonPipeline};

    let mut args = std::env::args().skip(1);
    let api = match args.next().as_deref() {
        #[cfg(feature = "vulkan")]
        Some("vulkan") => RuntimeConfig::Vulkan(Default::default()),
        #[cfg(all(windows, feature = "d3d12"))]
        Some("d3d12") => RuntimeConfig::D3D12(Default::default()),
        _ => return Err("select vulkan or d3d12 and enable its Cargo feature".into()),
    };
    let format = api.shader_format();
    let root = args
        .next()
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("SASHIKO_EXAMPLE_SHADER_ROOT").map(std::path::PathBuf::from))
        .ok_or("pass the cooked Toon shader directory after the backend")?;
    let path = root
        .join(format.asset_directory())
        .join(format!("toon.frag.{}", format.extension()));
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let program = toon_program::import(format, &bytes, false)?;

    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let points = [[-0.6, -0.6, 0.5], [0.6, -0.6, 0.5], [0., 0.6, 0.5]];
    let mesh = meshes.create(MeshData::unlit(
        &points.map(|position| Vertex {
            position,
            color: [1.; 4],
        }),
        &[0, 2, 1],
    )?)?;
    let mut palette = MaterialTable::default();
    let slot = palette.insert(ToonMaterial {
        color: [0.9, 0.1, 0.1, 1.],
    });
    let objects = [Instance::new(mesh, slot)];
    let camera = Camera::new(
        IDENTITY,
        [0., 0., -1.],
        [0., 0., 1.],
        [1., 2.],
        Projection::Orthographic,
    )?;
    let views = [
        CameraView {
            id: ViewId(1),
            extent: [64, 64],
            camera,
        },
        CameraView {
            id: ViewId(2),
            extent: [32, 32],
            camera,
        },
    ];

    type Scene = GeometryScene<MaterialTable<ToonMaterial>>;
    let mut driver = ViewRenderer::<Scene>::new();
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    meshes.reserve(&mut prep)?;
    for view in &views {
        let id = driver.prepare_pipeline(
            ToonPipeline::new(program.clone(), objects.len()),
            view.extent,
            NonZeroUsize::MIN,
            None,
            &mut prep,
        )?;
        driver.register_view(id, view)?;
        prep.reserve_readback("toon pixels")?;
    }
    let limits = prep.runtime_limits(Default::default())?;
    let mut pool = GraphPool::new(limits.graph, 1)?;
    let mut runtime = Runtime::new(api, limits, prep.working_set())?;
    if let Some(upload) = meshes.prepare_gpu(&mut runtime, &mut pool)? {
        drop(
            runtime
                .wait_for_frame(upload, Duration::from_secs(15))?
                .ok_or("upload timed out")?,
        );
    }
    for view in &views {
        let id = driver.pipeline_for_view(view.id)?;
        assert!(driver.initialize_pipeline(id, &mut runtime)?.is_none());
    }
    driver.prepare_all(Geometry::new(&meshes, &palette, &objects))?;

    for step in 0..12 {
        if step == 1 {
            // Rebind the palette without replacing the mesh, instance or cameras.
            palette.bind(
                slot,
                ToonMaterial {
                    color: [0.1, 0.9, 0.1, 1.],
                },
            );
            let changed = Geometry::new(&meshes, &palette, &objects);
            assert!(
                driver
                    .begin_frame(&mut pool)?
                    .bind_for_view(views[0].id, changed)
                    .is_err()
            );
            driver.prepare_all(changed)?;
        }
        #[cfg(feature = "memory-profiling")]
        let before = sashiko_renderer::core::measurement::Snapshot::now();
        let input = Geometry::new(&meshes, &palette, &objects);
        let mut frame = driver.begin_frame(&mut pool)?;
        let reads = views.map(|view| -> sashiko_renderer::PipelineResult<_> {
            let images = frame.draw_scene(&view, input)?;
            Ok(frame.graph().readback_image("toon pixels", images.color)?)
        });
        let [main, small] = reads;
        let reads = [main?, small?];
        let sent = frame.submit(&mut runtime)?;
        let mut result = runtime
            .wait_for_frame(sent.id(), Duration::from_secs(15))?
            .ok_or("toon timed out")?;
        let mut counts = [0; 2];
        for (i, read) in reads.into_iter().enumerate() {
            let mut storage = [0u8; 64 * 64 * 8];
            let side = views[i].extent[0] as usize;
            let pixels = &mut storage[..side * side * 8];
            result.readback_into(read, pixels)?;
            let expected = if step == 0 {
                [0, 60, 0, 0, 0, 0, 0, 60]
            } else {
                [0, 0, 0, 60, 0, 0, 0, 60]
            };
            // Every covered RGBA16F sample is opaque and on the expected quantization band.
            for pixel in pixels.as_chunks::<8>().0 {
                if *pixel != [0; 8] {
                    assert_eq!(*pixel, expected);
                    counts[i] += 1;
                }
            }
        }
        assert_eq!(counts, [722, 200]);
        drop((result, sent));
        meshes.collect_gpu(&mut runtime)?;
        #[cfg(feature = "memory-profiling")]
        if step >= 4 {
            let usage = sashiko_renderer::core::measurement::Snapshot::now().since(before);
            assert!(usage.is_allocation_free(), "{usage:?}");
        }
        if step < 2 {
            println!("frame {step} covered pixels {counts:?}");
        }
    }
    driver.clear(&mut runtime)?;
    meshes.release_gpu(&mut runtime)?;
    validation::check_validation(runtime)?;
    println!(
        "12 frames verified, memory counters enabled {}",
        cfg!(feature = "memory-profiling")
    );
    Ok(())
}

#[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
fn main() {
    eprintln!("Enable the vulkan or d3d12 feature.");
    std::process::exit(2);
}
