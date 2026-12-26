//! One GPU frame renders two techniques at different extents from shared assets.
use sashiko_renderer_core::{graph::ImageDesc, runtime::RuntimeConfig};
use sashiko_renderer_pbr::{
    PipelineResult,
    material::{Materials, UnlitParams},
    mesh::{MeshCapacity, MeshData, Meshes, unlit::Vertex},
    pbr::{Projection, ViewInput},
    pipeline::*,
    scene::RenderObject,
    techniques::GeometryPrograms,
    view::{CameraView, IDENTITY, ViewId},
};
use std::time::Duration;

pub fn check(api: RuntimeConfig) -> PipelineResult<()> {
    let size = [8, 8];
    let minimap_size = [4, 4];
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let vertices = [[-1., -1., 0.5], [0., 1., 0.5], [1., -1., 0.5]].map(|position| Vertex {
        position,
        color: [1.; 4],
    });
    let mesh = meshes.create(MeshData::unlit(&vertices, &[0, 1, 2])?)?;
    let mut materials = Materials::default();
    let material = sashiko_renderer::instance::MaterialSlot::fresh();
    materials.create_unlit_at(
        material,
        UnlitParams {
            color: [1., 0.2, 0.1, 1.],
        },
    )?;
    let objects = [RenderObject::new(mesh, material)];
    let camera = CameraView {
        id: ViewId(0),
        extent: size,
        camera: ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            Projection::Orthographic,
        )?,
    };
    let minimap = CameraView {
        id: ViewId(1),
        extent: minimap_size,
        ..camera
    };
    let programs = super::views::output_assets::load(
        api,
        sashiko_renderer_pbr::passes::output::SdrOutput::display(false),
    )?;
    let mut main = CameraGroup::standard(
        camera,
        GeometryPrograms::Standard,
        StandardConfig::new(size).with_shader_assets(super::views::output_assets::pbr(api)?),
    );
    main.output = Some(programs.clone());
    let mut setup = RendererSetup::new(main);
    let mut group = CameraGroup::custom(minimap, move |extent, limits, defs, templates| {
        super::toon_pipeline::prepare(api, extent, limits, defs, templates)
    });
    group.output = Some(programs.clone());
    setup.add_group(group);
    setup.mesh_upload_bytes = 16;
    let mut plan = setup.prepare(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
    for [w, h] in [size, minimap_size] {
        plan.reserve_readback("result", ImageDesc::rgba8(w, h))?;
    }
    let limits = plan.scene_limits();
    let mut build = plan.begin_build(api)?;
    while build.poll()?.is_pending() {
        std::thread::yield_now();
    }
    let mut renderer = build.finish()?;
    let scene = SceneInput::new(&meshes, &materials, &objects);
    let mut frame = renderer.begin_frame()?;
    let mut draw = |camera: &CameraView| -> PipelineResult<_> {
        let hdr = frame.draw_scene(camera, scene)?.color;
        let sdr = frame.write_output(camera.id, hdr, 1., None)?;
        Ok(frame.graph().readback_image("result", sdr.raw_image())?)
    };
    let main_read = draw(&camera)?;
    let map_read = draw(&minimap)?;
    let compiled = frame.compile()?;
    assert_eq!(
        compiled
            .ordered_pass_names()
            .filter(|name| *name == "result")
            .count(),
        2
    );
    let receipt = compiled.submit()?;
    let mut result = renderer
        .runtime()
        .wait_for_frame(receipt.id(), Duration::from_secs(10))?
        .ok_or("timed out")?;
    let mut a = [0; 8 * 8 * 4];
    let mut b = [0; 4 * 4 * 4];
    result.readback_into(main_read, &mut a)?;
    result.readback_into(map_read, &mut b)?;
    assert!(a[144] > a[145] && b[40] > b[41]);
    assert_ne!(a[144..148], b[40..44]);
    drop((result, receipt));
    let mut rt = renderer.into_runtime()?;
    // Compare every output byte against the independent low-level assembly path.
    let mut driver = ViewRenderer::new();
    let n = limits.frames_in_flight;
    let mut prep = sashiko_renderer_core::capacity::Preparation::new(n);
    let standard = driver.prepare_pipeline(
        StandardPipeline::forward_plus(size, limits, super::views::output_assets::pbr(api)?)?,
        size,
        n,
        Some(programs.clone()),
        &mut prep,
    )?;
    // Two scene types can reuse the very same object slice and slot. Here the
    // minimap has its own camera type and palette, with no standard materials.
    use super::toon_pipeline::toon::{ToonMaterial, ToonPipeline};
    use sashiko_renderer::{
        instance::{Geometry, MaterialTable},
        pipeline::GeometryScene,
    };
    type MapScene =
        GeometryScene<MaterialTable<ToonMaterial>, sashiko_renderer_pbr::scene::SurfaceInstance>;
    let mut map_driver = sashiko_renderer::pipeline::ViewRenderer::<MapScene>::new();
    let mut palette = MaterialTable::default();
    palette.bind(
        material,
        ToonMaterial {
            color: [1., 0.2, 0.1, 1.],
        },
    );
    let map_input = Geometry::new(&meshes, &palette, &objects);
    let map_view = sashiko_renderer::view::CameraView {
        camera: minimap.camera.camera,
        id: minimap.id,
        extent: minimap.extent,
    };
    let toon = map_driver.prepare_pipeline(
        ToonPipeline::new(
            super::views::toon::load_program(api, false)?,
            limits.max_draws,
        ),
        minimap_size,
        n,
        Some(programs),
        &mut prep,
    )?;
    rt.prepare_working_set(prep.working_set())?;
    if let Some(frame) = driver.initialize_pipeline(standard, &mut rt)? {
        drop(
            rt.wait_for_frame(frame, Duration::from_secs(10))?
                .ok_or("reference setup timeout")?,
        );
    }
    assert!(map_driver.initialize_pipeline(toon, &mut rt)?.is_none());
    driver.register_view(standard, &camera)?;
    driver.prepare_scene(standard, scene)?;
    map_driver.register_view(toon, &map_view)?;
    map_driver.prepare_scene(toon, map_input)?;

    let mut pool = sashiko_renderer_core::graph::GraphPool::new(rt.limits().graph, 1)?;
    let mut frame = driver.begin_host_frame(pool.begin()?)?;
    let hdr = frame.draw_scene(&camera, scene)?.color;
    let color = frame.write_output(camera.id, hdr, 1., None)?;
    let main_read = frame.graph().readback_image("result", color.raw_image())?;
    let (graph, mut main_history) = frame.finish_recording()?;

    let mut map = map_driver.begin_host_frame(graph)?;
    let hdr = map.draw_scene(&map_view, map_input)?.color;
    let color = map.write_output(map_view.id, hdr, 1., None)?;
    let map_read = map.graph().readback_image("result", color.raw_image())?;
    let (graph, mut map_history) = map.finish_recording()?;
    let reference = rt.submit(&graph.compile()?)?;
    main_history.publish(&reference)?;
    map_history.publish(&reference)?;
    drop((main_history, map_history));
    let reads = [main_read, map_read];
    let mut result = rt
        .wait_for_frame(reference.id(), Duration::from_secs(10))?
        .ok_or("reference timeout")?;
    for (read, expected) in reads.into_iter().zip([a.as_slice(), b.as_slice()]) {
        let mut pixels = vec![0; expected.len()];
        result.readback_into(read, &mut pixels)?;
        assert_eq!(pixels, expected);
    }
    drop((reference, result));
    map_driver.clear(&mut rt)?;
    driver.clear(&mut rt)?;
    meshes.release_gpu(&mut rt)?;
    materials.clear(&mut rt)?;
    super::validation::check_validation(rt)
}
