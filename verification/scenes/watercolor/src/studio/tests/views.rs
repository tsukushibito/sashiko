//! Exercise the public pipeline directly, without the Lab's SDR encoder.
mod points;
mod reflected;
mod strokes;

use super::*;
use sashiko_renderer::{
    instance::Geometry,
    pipeline::{PipelineId, ViewRenderer},
    view::{CameraView, ViewId},
};
use sashiko_renderer_watercolor::{
    WatercolorCamera, WatercolorMaterial, WatercolorMaterials, WatercolorPipeline,
    WatercolorPrograms, WatercolorScene,
};

#[cfg(not(target_arch = "wasm32"))]
type Backend<'a> = &'a str;

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
struct Backend<'a> {
    canvas: &'a sashiko_renderer::core::webgpu::CanvasTarget,
    stages: &'a crate::browser::Stages,
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn verify(
    canvas: &sashiko_renderer::core::webgpu::CanvasTarget,
    stages: &crate::browser::Stages,
) -> PipelineResult<()> {
    let backend = Backend { canvas, stages };
    two_views(backend).await?;
    points::verify_lights(backend).await?;
    reflected::verify_plane(backend).await?;
    reflected::verify_instances(backend).await?;
    strokes::crease(backend).await?;
    for size in [[256, 64], [257, 65]] {
        strokes::diffusion(backend, size).await?;
    }
    Ok(())
}

fn trace(backend: Backend<'_>, message: String) {
    #[cfg(not(target_arch = "wasm32"))]
    println!("{backend} {message}");
    #[cfg(target_arch = "wasm32")]
    {
        let _ = backend;
        web_sys::console::log_1(&format!("WebGPU watercolor {message}").into());
    }
}

struct Views<E: 'static = Extras, C: Copy + 'static = WatercolorCamera> {
    renderer: ViewRenderer<WatercolorScene<E, C>>,
    group: PipelineId,
    pool: GraphPool,
    runtime: Runtime,
}

async fn prepare(
    backend: Backend<'_>,
    meshes: &mut Meshes,
    limit: usize,
    views: &[CameraView<WatercolorCamera>],
) -> PipelineResult<Views> {
    prepare_with(backend, meshes, views, None, |programs, _| {
        WatercolorPipeline::<Extras>::new(programs, limit, 128)
    })
    .await
}

async fn prepare_with<
    E: 'static,
    C: Copy + 'static,
    P: sashiko_renderer::pipeline::ViewPipeline<Scene = WatercolorScene<E, C>> + 'static,
>(
    backend: Backend<'_>,
    meshes: &mut Meshes,
    views: &[CameraView<C>],
    finish: Option<&mut Option<sashiko_renderer_watercolor::SheetFinish>>,
    make: impl FnOnce(
        WatercolorPrograms,
        sashiko_renderer::core::program::ShaderFormat,
    ) -> PipelineResult<P>,
) -> PipelineResult<Views<E, C>> {
    #[cfg(not(target_arch = "wasm32"))]
    let mut api = Options::parse(
        backend,
        ["--window", "--neutral"].map(str::to_owned).into_iter(),
    )?
    .api;
    #[cfg(target_arch = "wasm32")]
    let mut api = RuntimeConfig::WebGpu(Default::default());
    #[cfg(target_arch = "wasm32")]
    let programs =
        WatercolorPrograms::import(api.shader_format(), &|name: &str| backend.stages.read(name))?;
    #[cfg(not(target_arch = "wasm32"))]
    let programs = WatercolorPrograms::load(api.shader_format(), &crate::artist::shader_root())?;
    let pipeline = make(programs, api.shader_format())?;
    let mut renderer = ViewRenderer::new();
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    meshes.reserve(&mut prep)?;
    let group = renderer.prepare_pipeline(
        pipeline,
        views[0].extent,
        NonZeroUsize::new(views.len()).unwrap(),
        None,
        &mut prep,
    )?;
    for camera in views {
        renderer.register_view(group, camera)?;
        prep.reserve_readback(CAPTURE)?;
    }
    if let Some(out) = finish {
        use sashiko_renderer::core::{capacity::GraphRequirements, graph::ImageDesc};
        let format = api.shader_format();
        let sheet = sashiko_renderer_watercolor::SheetFinish::import(format, |name| {
            #[cfg(not(target_arch = "wasm32"))]
            {
                Ok(std::fs::read(
                    crate::artist::shader_root()
                        .join(format.asset_directory())
                        .join(name),
                )?)
            }
            #[cfg(target_arch = "wasm32")]
            backend.stages.read(name)
        })?;
        let [w, h] = views[0].extent;
        sheet.reserve(&mut prep, [w, h])?;
        prep.reserve_transient_image("swatch", ImageDesc::rgba8(w, h))?;
        prep.add_graph_requirements(GraphRequirements {
            passes: 1,
            accesses: 1,
            upload_bytes: (w * h * 4) as usize,
            name_bytes: 64,
            ..Default::default()
        })?;
        *out = Some(sheet);
    }
    api.fit_preparation(&prep, 1 << 20, 1 << 20)?;
    let limits = prep.runtime_limits(Default::default())?;
    let mut pool = GraphPool::new(limits.graph, 1)?;
    #[cfg(target_arch = "wasm32")]
    let mut runtime = {
        let RuntimeConfig::WebGpu(config) = api;
        Runtime::from_webgpu_device(
            backend.canvas.device(),
            backend.canvas.queue(),
            config,
            limits,
            prep.working_set(),
        )
        .await?
    };
    #[cfg(not(target_arch = "wasm32"))]
    let mut runtime = Runtime::new(api, limits, prep.working_set())?;
    if let Some(id) = meshes.prepare_gpu(&mut runtime, &mut pool)? {
        wait(&mut runtime, id).await?;
    }
    if let Some(id) = renderer.initialize_pipeline(group, &mut runtime)? {
        wait(&mut runtime, id).await?;
    }
    Ok(Views {
        renderer,
        group,
        pool,
        runtime,
    })
}

async fn two_views(backend: Backend<'_>) -> PipelineResult<()> {
    let mut scene = layers()?;
    let mut paints = WatercolorMaterials::default();
    for paint in &scene.paints {
        paints.bind(paint.slot, WatercolorMaterial::new(paint.color));
    }
    let size = [64, 64];
    let base = still::camera(size, [0., 0., 8.])?;
    let mut views = [0u64, 1].map(|n| {
        let mut camera = WatercolorCamera::new(base);
        camera.settings.view = WatercolorView::Wash;
        camera.settings.paper = if n == 0 { [1., 0., 0.] } else { [0., 0., 1.] };
        CameraView {
            id: ViewId(n + 1),
            extent: size,
            camera,
        }
    });
    let Views {
        mut renderer,
        group,
        mut pool,
        mut runtime,
    } = prepare(backend, &mut scene.meshes, scene.objects.len(), &views).await?;
    renderer.prepare_all(Geometry::new(&scene.meshes, &paints, &scene.objects))?;

    let slot = scene.paints[1].slot;
    paints.bind(slot, WatercolorMaterial::new([f32::NAN; 3]));
    assert!(
        renderer
            .prepare_all(Geometry::new(&scene.meshes, &paints, &scene.objects))
            .is_err()
    );
    paints.bind(slot, WatercolorMaterial::new([0.8; 3]));
    let changed = Geometry::new(&scene.meshes, &paints, &scene.objects);
    assert!(
        renderer
            .begin_frame(&mut pool)?
            .bind_scene(group, changed)
            .is_err()
    );
    renderer.prepare_all(changed)?;

    // A caller can size a replacement pipeline using the same typed limit
    // as PBR. Exceeding the limit must not poison the next frame.
    {
        use sashiko_renderer::core::graph::{GraphCapacityError, GraphCapacityKind};
        let extra = [scene.objects[0], scene.objects[1], scene.objects[0]];
        let mut frame = renderer.begin_frame(&mut pool)?;
        let error = frame
            .draw_scene(&views[0], Geometry::new(&scene.meshes, &paints, &extra))
            .err()
            .ok_or("expected the draw limit")?;
        assert_eq!(
            error.capacity(),
            Some(GraphCapacityError {
                kind: GraphCapacityKind::Draws,
                limit: 2,
                required: Some(3)
            })
        );
    }

    for i in 0..10 {
        // Also draw the empty wash, then a hidden shadow caster and a visible surface.
        scene.objects[0].camera_visible = i % 2 == 0;
        scene.objects[1].camera_visible = i % 3 != 0;
        views[1].camera.points = if i % 2 == 0 {
            points::pair(i as f32, 2.)?
        } else {
            Default::default()
        };
        #[cfg(all(feature = "memory-profiling", not(target_arch = "wasm32")))]
        let before = sashiko_renderer::core::measurement::Snapshot::now();
        let mut frame = renderer.begin_frame(&mut pool)?;
        let bound =
            frame.bind_scene(group, Geometry::new(&scene.meshes, &paints, &scene.objects))?;
        let mut record = |view| -> PipelineResult<_> {
            let images = frame.draw_view(bound, view)?;
            assert!(images.depth.is_some());
            Ok(frame.graph().readback_image(CAPTURE, images.color)?)
        };
        let reads = [record(&views[0])?, record(&views[1])?];
        let sent = frame.submit(&mut runtime)?;
        let mut result = crate::completed(&mut runtime, sent.id()).await?;
        for (view, read) in reads.into_iter().enumerate() {
            let mut data = [0u8; 64 * 64 * 8];
            result.readback_into(read, &mut data)?;
            let mut painted = false;
            for p in data.as_chunks::<8>().0 {
                let [r, g, b, a]: [u16; 4] =
                    std::array::from_fn(|k| u16::from_le_bytes([p[2 * k], p[2 * k + 1]]));
                assert_eq!(g, 0);
                assert_eq!(a, 0x3c00); // 1.0 in binary16
                let (ink, other) = if view == 0 { (r, b) } else { (b, r) };
                assert_eq!(other, 0);
                assert!((1..=0x3c00).contains(&ink));
                painted |= ink < 0x3c00;
            }
            assert_eq!(painted, scene.objects.iter().any(|o| o.camera_visible));
        }
        drop((result, sent));
        scene.meshes.collect_gpu(&mut runtime)?;
        runtime.collect_released_images()?;
        #[cfg(all(feature = "memory-profiling", not(target_arch = "wasm32")))]
        if i >= 4 {
            let delta = sashiko_renderer::core::measurement::Snapshot::now().since(before);
            assert!(delta.is_allocation_free(), "{backend} frame {i}: {delta:?}");
        }
    }
    renderer.clear(&mut runtime)?;
    scene.meshes.release_gpu(&mut runtime)?;
    runtime.collect_released_images()?;
    #[cfg(not(target_arch = "wasm32"))]
    validation(runtime)?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn simultaneous_cameras_keep_their_own_paper_after_rebinding() -> PipelineResult<()> {
    #[cfg(feature = "vulkan")]
    pollster::block_on(two_views("vulkan"))?;
    #[cfg(all(windows, feature = "d3d12"))]
    pollster::block_on(two_views("d3d12"))?;
    Ok(())
}
