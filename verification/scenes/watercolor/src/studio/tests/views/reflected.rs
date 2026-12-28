//! A blue plane seen vertically. Three overlapping panels test an
//! off-camera source, a submerged occluder and a disabled layer.
use super::*;
use sashiko_renderer::camera::{Camera, Projection};
use sashiko_renderer_watercolor::{
    PlanarCamera, PlanarPipeline, PlanarPrograms, PlanarReflection, ReflectionRole,
    ReflectionSettings, SurfaceRipple, SurfaceWave, WatercolorPointLight, WatercolorPointLights,
};

type Panel = Instance<ReflectionRole>;

pub(super) async fn verify_plane(backend: Backend<'_>) -> PipelineResult<()> {
    let size = [192, 96];
    let smaller = [97, 47];
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 4,
        retired_mesh_versions: 0,
    })?;
    let mut paints = WatercolorMaterials::default();
    let mut panel = |[x0, z0, x1, z1]: [f32; 4], y: f32, color, role| -> PipelineResult<Panel> {
        let vertices = [[x0, z0], [x1, z0], [x1, z1], [x0, z1]].map(|[x, z]| {
            SurfaceVertex::new([x, y, z], [0., 1., 0.], [1., 0., 0., 1.], [0.; 2]).unwrap()
        });
        let mesh = meshes.create(MeshData::surface(&vertices, &[0, 2, 1, 0, 3, 2])?)?;
        let mut p = Panel::new(mesh, paints.insert(WatercolorMaterial::new(color)));
        p.surface = role;
        p.casts_shadow = false;
        p.camera_visible = role == ReflectionRole::Surface;
        Ok(p)
    };
    let rect = [-2.5, -1.4, -0.5, 0.3];
    let objects = [
        panel(
            [-4., -2., 4., 2.],
            1.5,
            [0.03, 0.17, 0.33],
            ReflectionRole::Surface,
        )?,
        panel(rect, 2.75, [0.5, 0.1, 0.1], ReflectionRole::Source)?,
        panel([-3., -1.5, 2.5, 1.75], 0.9, [1.; 3], ReflectionRole::Source)?,
        panel([-1., -1., 3., 1.5], 2.1, [1.; 3], ReflectionRole::Excluded)?,
    ];
    let mut base = strokes::camera(
        size,
        Camera::new(
            [
                [0.25, 0., 0., 0.],
                [0., 0., -0.1, 0.],
                [0., 0.5, 0., 0.],
                [0., 0., 0.5, 1.],
            ],
            [0., 6., 0.],
            [0., -1., 0.],
            [1., 11.],
            Projection::Orthographic,
        )?,
    )
    .camera;
    base.light.direction = [0., -1., 0.];
    let mut view = CameraView {
        id: ViewId(1),
        extent: size,
        camera: PlanarCamera {
            base,
            reflection: None,
        },
    };
    let mut driver = prepare_with(backend, &mut meshes, &[view], |programs, format| {
        #[cfg(not(target_arch = "wasm32"))]
        let shaders = PlanarPrograms::load(format, &crate::artist::shader_root())?;
        #[cfg(target_arch = "wasm32")]
        let shaders = PlanarPrograms::import(format, |name| backend.stages.read(name))?;
        PlanarPipeline::new(
            WatercolorPipeline::new(programs, 4, 128)?,
            shaders,
            &[size, smaller],
            2,
            1,
            |p: &Panel| p.surface,
        )
    })
    .await?;
    let settings = ReflectionSettings {
        center: [0., 1.5, 0.],
        half_size: [4., 2.],
        strength: [0.75, 0.95],
        blur: 0.,
        ..Default::default()
    };
    let still = PlanarReflection::new(size, settings, &[], &[])?;
    let waves = PlanarReflection::new(
        smaller,
        settings,
        &[SurfaceWave {
            k: [0.7, 0.],
            amplitude: 0.22,
            phase: 1.75,
        }],
        &[],
    )?;
    let ripple = PlanarReflection::new(
        size,
        settings,
        &[],
        &[SurfaceRipple {
            center: [-1.7, -0.5],
            radius: 1.,
            width: 0.58,
            slope: 0.27,
        }],
    )?;
    let at = |x: usize, y: usize| y * 192 + x;
    let dry = driver.red(&view, &meshes, &paints, &objects).await?;
    view.camera.reflection = Some(still);
    let image = driver.red(&view, &meshes, &paints, &objects).await?;
    let probe = at(60, 34);
    assert!(image[probe] > dry[probe] + 0.28);
    // The negative-Z panel is above the centre line of the image.
    // Clipping below water and selecting layers must both leave clear water.
    for q in [at(60, 75), at(118, 34), at(159, 50)] {
        assert_eq!(image[q], dry[q]);
    }
    let mut excluded = objects;
    excluded[1].surface = ReflectionRole::Excluded;
    assert_eq!(dry, driver.red(&view, &meshes, &paints, &excluded).await?);
    view.camera.base.points = WatercolorPointLights::new(&[WatercolorPointLight {
        position: [-1.5, 2.25, -0.6],
        color: [1., 0.4, 0.1],
        intensity: 3.,
        radius: 0.743,
    }])?;
    let lit = driver.red(&view, &meshes, &paints, &objects).await?;
    assert!(lit[probe] > image[probe] + 0.03);
    let extended = at(60, 58);
    let spread =
        |streak| PlanarReflection::new(size, ReflectionSettings { streak, ..settings }, &[], &[]);
    view.camera.reflection = Some(spread(0.0001)?);
    assert_eq!(lit, driver.red(&view, &meshes, &paints, &objects).await?);
    view.camera.reflection = Some(spread(9.)?);
    let streak = driver.red(&view, &meshes, &paints, &objects).await?;
    assert!(streak[extended] > lit[extended] + 0.02);
    assert_eq!(streak[at(108, 35)], lit[at(108, 35)]);
    trace(
        backend,
        format!("vertical {:0.5} to {:0.5}", lit[extended], streak[extended]),
    );
    // An independent response on the receiver must leave the reflected
    // source unchanged, even when the light overlaps both layers.
    let muted = PlanarReflection::new(
        size,
        ReflectionSettings {
            point_response: 0.,
            ..settings
        },
        &[],
        &[],
    )?;
    view.camera.reflection = Some(muted);
    let muted_source = driver.red(&view, &meshes, &paints, &objects).await?;
    assert_eq!(lit[probe], muted_source[probe]);
    view.camera.base.points = WatercolorPointLights::new(&[WatercolorPointLight {
        position: [1., 2.1, 0.],
        color: [1., 0.5, 0.25],
        intensity: 4.,
        radius: 1.5,
    }])?;
    let direct = at(120, 48);
    let low = driver.red(&view, &meshes, &paints, &objects).await?;
    view.camera.reflection = Some(still);
    let high = driver.red(&view, &meshes, &paints, &objects).await?;
    assert_eq!(image[direct], low[direct]);
    assert!(high[direct] > low[direct] + 0.18);
    trace(
        backend,
        format!("receiver {:0.5} direct {:0.5}", low[direct], high[direct]),
    );
    view.camera.base.points = Default::default();
    view.camera.reflection = Some(ripple);
    let rings = driver.red(&view, &meshes, &paints, &objects).await?;
    view.camera.reflection = Some(waves);
    let breeze = driver.red(&view, &meshes, &paints, &objects).await?;
    let changed = |a: &[f32]| {
        image
            .iter()
            .zip(a)
            .filter(|(x, y)| (*x - *y).abs() > 0.02)
            .count()
    };
    trace(
        backend,
        format!(
            "reflection dry {:0.5} still {:0.5} lit {:0.5} rings {} wave {}",
            dry[probe],
            image[probe],
            lit[probe],
            changed(&rings),
            changed(&breeze)
        ),
    );
    assert!(changed(&rings) > 8 && changed(&breeze) > 16);
    assert_eq!(rings[probe], image[probe]);
    view.camera.reflection = Some(PlanarReflection::new([90, 90], settings, &[], &[])?);
    assert!(driver.red(&view, &meshes, &paints, &objects).await.is_err());
    view.camera.reflection = Some(still);
    for (index, role) in [(3, ReflectionRole::Source), (1, ReflectionRole::Surface)] {
        let mut too_many = objects;
        too_many[index].surface = role;
        too_many[index].camera_visible = true;
        let mut frame = driver.renderer.begin_frame(&mut driver.pool)?;
        let e = frame
            .draw_scene(&view, Geometry::new(&meshes, &paints, &too_many))
            .err()
            .ok_or("missing reflection draw limit")?;
        assert!(e.capacity().is_some());
    }
    assert_eq!(image, driver.red(&view, &meshes, &paints, &objects).await?);
    view.camera.reflection = None;
    assert_eq!(dry, driver.red(&view, &meshes, &paints, &objects).await?);
    // The same panel with an oblique projection. Its reflected centre
    // is at (-1.5, 0.25, -0.55). The camera sees it through a different
    // part of the receiving plane than the real panel.
    view.camera.base.camera = Camera::new(
        [
            [1.5, 0., 0., 0.],
            [0., 1.8, -0.88, -0.8],
            [0., 2.4, 0.66, 0.6],
            [0., -2.7, 6.82, 7.2],
        ],
        [0., 6.3, -3.6],
        [0., -0.8, 0.6],
        [1., 11.],
        Projection::Perspective,
    )?;
    let plain = driver.red(&view, &meshes, &paints, &objects).await?;
    view.camera.reflection = Some(still);
    let tilted = driver.red(&view, &meshes, &paints, &objects).await?;
    assert!(tilted[at(64, 22)] > plain[at(64, 22)] + 0.2);
    assert_eq!(tilted[at(64, 57)], plain[at(64, 57)]);
    view.camera.base = base;
    view.camera.base.light.center = [0., 1.5, 0.];
    view.camera.base.light.radius = 5.;
    view.camera.base.settings.shadows = 1.;
    let mut shadowed = objects;
    shadowed[2].casts_shadow = true;
    let shade = driver.red(&view, &meshes, &paints, &shadowed).await?;
    trace(
        backend,
        format!(
            "tilted reflection {:0.5}, shadow {:0.5}",
            tilted[at(64, 22)],
            shade[probe]
        ),
    );
    assert!(shade[probe] < image[probe] - 0.05);
    view.camera.base = base;
    let mut data = vec![0u8; 192 * 96 * 8];
    for i in 0..12 {
        view.camera.reflection = [Some(still), None, Some(waves), Some(ripple)][i % 4];
        #[cfg(all(feature = "memory-profiling", not(target_arch = "wasm32")))]
        let before = sashiko_renderer::core::measurement::Snapshot::now();
        let mut frame = driver.renderer.begin_frame(&mut driver.pool)?;
        let images = frame.draw_scene(&view, Geometry::new(&meshes, &paints, &objects))?;
        let read = frame.graph().readback_image(CAPTURE, images.color)?;
        let sent = frame.submit(&mut driver.runtime)?;
        let mut result = crate::completed(&mut driver.runtime, sent.id()).await?;
        result.readback_into(read, &mut data)?;
        drop((result, sent));
        meshes.collect_gpu(&mut driver.runtime)?;
        driver.runtime.collect_released_images()?;
        #[cfg(all(feature = "memory-profiling", not(target_arch = "wasm32")))]
        if i >= 4 {
            let delta = sashiko_renderer::core::measurement::Snapshot::now().since(before);
            assert!(
                delta.is_allocation_free(),
                "{backend} reflection frame {i}: {delta:?}"
            );
        }
    }
    driver.finish(&mut meshes)?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn reflection_obeys_plane_clipping_and_selection() -> PipelineResult<()> {
    #[cfg(feature = "vulkan")]
    pollster::block_on(verify_plane("vulkan"))?;
    #[cfg(all(windows, feature = "d3d12"))]
    pollster::block_on(verify_plane("d3d12"))?;
    Ok(())
}
