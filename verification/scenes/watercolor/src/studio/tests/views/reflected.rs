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
    let mut driver = prepare_with(backend, &mut meshes, &[view], None, |programs, format| {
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

pub(super) async fn verify_instances(backend: Backend<'_>) -> PipelineResult<()> {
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
    let mut objects = [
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
    let view = CameraView {
        id: ViewId(1),
        extent: size,
        camera: PlanarCamera {
            base,
            reflection: None,
        },
    };
    let light = std::rc::Rc::new(std::cell::Cell::new(
        sashiko_renderer_watercolor::Indirect::hemispheres([0.21; 3], [0.09; 3])?,
    ));
    let spots = std::rc::Rc::new(std::cell::RefCell::new(
        sashiko_renderer_watercolor::CapsuleLighting::default(),
    ));
    let mut sheet = None;
    let mut driver = prepare_with(
        backend,
        &mut meshes,
        &[view],
        Some(&mut sheet),
        |programs, format| {
            #[cfg(not(target_arch = "wasm32"))]
            let shaders = PlanarPrograms::load(format, &crate::artist::shader_root())?;
            #[cfg(target_arch = "wasm32")]
            let shaders = PlanarPrograms::import(format, |name| backend.stages.read(name))?;
            let read = |name: &str| -> PipelineResult<Vec<u8>> {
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
            };
            let batches = sashiko_renderer_watercolor::BatchPrograms::import(format, read)?;
            let detail = sashiko_renderer_watercolor::DetailPrograms::import(format, read)?;
            PlanarPipeline::new(
                WatercolorPipeline::new(programs, 66, 128)?,
                shaders,
                &[size, smaller],
                2,
                1,
                |p: &Panel| p.surface,
            )?
            .batched(batches)?
            .with_detail(
                detail,
                std::rc::Rc::new(std::cell::Cell::new(
                    sashiko_renderer_watercolor::NearShadow {
                        center: [0.; 3],
                        radius: 2.,
                        blur: 0.14,
                        transition: 0.5,
                    },
                )),
            )?
            .with_dither(format, read, |p| {
                if p.surface == ReflectionRole::Source {
                    p.tint[3]
                } else {
                    1.
                }
            })?
            .with_indirect(light.clone())?
            .with_contact(
                sashiko_renderer_watercolor::ContactProgram::import(format, read)?,
                0.4,
                [0.3, 0.2, 0.1],
            )?
            .with_capsules(2, spots.clone())
        },
    )
    .await?;

    objects[1].camera_visible = true;
    objects[1].surface = ReflectionRole::Excluded;
    objects[1].casts_shadow = true;
    // Warm and cool swatches share the same stationary boundary.
    // The middle remains untouched and each stroke keeps its hue.
    let mut sheet = sheet.unwrap().with_edges(0.8, 0.9)?.with_feathering(0.7)?;
    assert!(sheet.set_relief(f32::NAN, 0.).is_err());
    assert!(sheet.set_relief(0., 1.01).is_err());
    let [w, h] = size;
    let mut previous = None;
    for pass in 0..4 {
        if pass == 2 {
            sheet.set_relief(0.55, 0.72)?;
        }
        let mut frame = driver.renderer.begin_frame(&mut driver.pool)?;
        let g = frame.graph();
        let input = g.image(
            "swatch",
            sashiko_renderer::core::graph::ImageDesc::rgba8(w, h),
        )?;
        let mut pixels = vec![0; (4 * w * h) as usize];
        for (i, rgba) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            rgba.copy_from_slice(if i % (w as usize) < (w / 2) as usize {
                &[92, 43, 18, 255]
            } else {
                &[18, 43, 92, 255]
            });
        }
        g.upload_image("swatch", input, &pixels)?;
        let source = g.image_view(input, 0, 0)?;
        assert!(sheet.record(g, source, size, f32::NAN, [1.; 3]).is_err());
        let result = sheet.record(g, source, size, 0.16, [1.; 3])?;
        let read = g.readback_image(CAPTURE, result)?;
        let sent = frame.submit(&mut driver.runtime)?;
        let mut done = crate::completed(&mut driver.runtime, sent.id()).await?;
        done.readback_into(read, &mut pixels)?;
        let at = |x: usize, y: usize| 4 * (y * w as usize + x);
        let mid = at(64, 48);
        if pass < 2 {
            assert_eq!(&pixels[mid..mid + 4], &[92, 43, 18, 255]);
        }
        for i in [at(0, 48), at(191, 48), at(96, 0), at(96, 95)] {
            let floor = if pass < 2 { 245 } else { 210 };
            assert!(pixels[i..i + 3].iter().all(|v| *v >= floor));
        }
        let mut thin = 0;
        for (i, c) in pixels.as_chunks::<4>().0.iter().enumerate() {
            if i % 192 < 96 {
                assert!(c[0] >= c[1] && c[1] >= c[2]);
            } else {
                assert!(c[0] <= c[1] && c[1] <= c[2]);
            }
            if (100..235).contains(&c[1]) {
                thin += 1;
            }
        }
        assert!(thin > 100);
        if let Some(other) = previous {
            if pass == 2 {
                assert_ne!(pixels, other);
                trace(backend, format!("relief {thin}"));
            } else {
                assert_eq!(pixels, other);
            }
        } else {
            trace(backend, format!("sheet {thin}"));
        }
        previous = Some(pixels);
    }
    let mut copies = [objects[1]; 66];
    for (i, object) in copies.iter_mut().enumerate() {
        object.transform =
            object
                .transform
                .with_translation([if i == 65 { 3. } else { 0. }, 0., 0.])?;
    }
    copies[65].tint[0] = 0.05;
    let reference = driver
        .red(&view, &meshes, &paints, &[copies[0], copies[65]])
        .await?;
    assert!(reference[42 * 192 + 60] > reference[42 * 192 + 132] + 0.05);
    let paged = driver.red(&view, &meshes, &paints, &copies).await?;
    assert_eq!(reference, paged);

    // Read the full-resolution wash before paper filtering. Two panels
    // share a draw. Moving the first must not move its screen mask or
    // change any pixel on the second.
    let mut raw = view;
    raw.camera.base.settings.view = sashiko_renderer_watercolor::WatercolorView::Wash;
    let mut pair = [copies[0], copies[65]];
    let solid = driver.red(&raw, &meshes, &paints, &pair).await?;
    pair[0].surface = ReflectionRole::Source;
    assert_eq!(solid, driver.red(&raw, &meshes, &paints, &pair).await?);
    // Exactly half of each 16x16 tile, anchored to the screen even
    // when the mesh moves. The other panel stays opaque.
    pair[0].tint[3] = 0.5;
    let image = driver.red(&raw, &meshes, &paints, &pair).await?;
    assert_eq!(image[42 * 192 + 132], solid[42 * 192 + 132]);
    let mut shifted = pair;
    shifted[0].transform = shifted[0].transform.with_translation([0.125, 0., 0.])?;
    let moved = driver.red(&raw, &meshes, &paints, &shifted).await?;
    for y in 30..54 {
        for x in 44..76 {
            let i = y * 192 + x;
            assert_eq!(image[i] < 0.99, (x + y) % 2 == 0);
            assert_eq!(image[i] < 0.99, moved[i] < 0.99);
        }
    }
    pair[0].tint[3] = 1.;
    assert_eq!(solid, driver.red(&raw, &meshes, &paints, &pair).await?);

    // At zero coverage both the cast shadow and the reflected panel
    // must match an otherwise identical camera-invisible source.
    let mut reflected = view;
    reflected.camera.base.settings.shadows = 1.;
    reflected.camera.base.light.direction = [0., 1., 0.];
    reflected.camera.base.light.center = [0., 1.5, 0.];
    reflected.camera.base.light.radius = 5.;
    reflected.camera.reflection = Some(PlanarReflection::new(
        size,
        ReflectionSettings {
            center: [0., 1.5, 0.],
            half_size: [4., 2.],
            ..Default::default()
        },
        &[],
        &[],
    )?);
    let mut panels = [objects[0], pair[0]];
    panels[1].tint[3] = 0.;
    let clear = driver.red(&reflected, &meshes, &paints, &panels).await?;
    panels[1].camera_visible = false;
    panels[1].tint[3] = 1.;
    assert_eq!(
        clear,
        driver.red(&reflected, &meshes, &paints, &panels).await?
    );
    panels[1].surface = ReflectionRole::Excluded;
    let unreflected = driver.red(&reflected, &meshes, &paints, &panels).await?;
    assert!(
        clear
            .iter()
            .zip(&unreflected)
            .any(|(a, b)| (a - b).abs() > 0.01)
    );

    // Isolate the shadow on a matte receiver so specular reflection
    // cannot hide a change in direct light.
    reflected.camera.reflection = None;
    reflected.camera.base.settings.view = sashiko_renderer_watercolor::WatercolorView::Shadows;
    panels[0] = objects[2];
    panels[0].surface = ReflectionRole::Excluded;
    panels[0].camera_visible = true;
    panels[1].surface = ReflectionRole::Source;
    let shadow = driver.red(&reflected, &meshes, &paints, &panels).await?;
    panels[1].camera_visible = true;
    panels[1].tint[3] = 0.;
    assert_eq!(
        shadow,
        driver.red(&reflected, &meshes, &paints, &panels).await?
    );
    panels[1].casts_shadow = false;
    let bright = driver.red(&reflected, &meshes, &paints, &panels).await?;
    assert!(shadow.iter().zip(&bright).any(|(a, b)| b - a > 0.1));

    let lit = light.replace(sashiko_renderer_watercolor::Indirect::default());
    let unlit = driver.red(&view, &meshes, &paints, &copies).await?;
    assert!(paged[42 * 192 + 60] > unlit[42 * 192 + 60] + 0.01);
    light.set(lit);
    let spot = sashiko_renderer::geometry::ShadowCapsule::new(
        [-1.6, 2.91, -0.25],
        [-1.4, 2.91, -0.25],
        0.18,
    )?;
    spots.borrow_mut().shapes.push(spot);
    let one = driver.red(&view, &meshes, &paints, &copies).await?;
    assert!(one[42 * 192 + 60] < paged[42 * 192 + 60] - 0.03);
    assert_eq!(one[42 * 192 + 132], paged[42 * 192 + 132]);
    spots.borrow_mut().shapes.push(spot);
    assert_eq!(one, driver.red(&view, &meshes, &paints, &copies).await?);
    spots.borrow_mut().shapes.clear();
    let fixed =
        sashiko_renderer_watercolor::Footprint::new([-1.5, 2.75, -0.25], [0.4, 0.15, 0.4], 0.75)?;
    spots.borrow_mut().footprints.push(fixed);
    let alone = driver.red(&view, &meshes, &paints, &copies).await?;
    assert!(alone[42 * 192 + 60] < paged[42 * 192 + 60] - 0.01);
    spots.borrow_mut().shapes.push(spot);
    let both = driver.red(&view, &meshes, &paints, &copies).await?;
    assert_eq!(
        both[42 * 192 + 60],
        one[42 * 192 + 60].min(alone[42 * 192 + 60])
    );
    spots.borrow_mut().shapes.clear();
    spots.borrow_mut().footprints.clear();
    let mut illuminated = view;
    let lamp = WatercolorPointLight {
        position: [-1.5, 4., -0.25],
        radius: 2.,
        color: [1., 0.5, 0.25],
        intensity: 2.,
    };
    illuminated.camera.base.points = WatercolorPointLights::new(&[lamp])?;
    let before = driver.red(&illuminated, &meshes, &paints, &copies).await?;
    let blocker = sashiko_renderer::geometry::ShadowCapsule::new(
        [-1.7, 3.35, -0.25],
        [-1.3, 3.35, -0.25],
        0.25,
    )?;
    illuminated.camera.base.points = illuminated
        .camera
        .base
        .points
        .with_shadows(&[(0, 0.16, 0.8)], &[blocker])?;
    let after = driver.red(&illuminated, &meshes, &paints, &copies).await?;
    let center = 42 * 192 + 60;
    assert!(after[center] < before[center] - 0.015);
    assert_eq!(after[center + 72], before[center + 72]);
    trace(
        backend,
        format!("local occlusion {:.5} {:.5}", before[center], after[center]),
    );
    use sashiko_renderer_watercolor::LightCurve;
    for curve in [
        LightCurve::Highlight { knee: 0.75 },
        LightCurve::Highlight { knee: 0.6 },
    ] {
        illuminated.camera.base.points =
            WatercolorPointLights::new(&[lamp])?.with_curve(Some(curve), 0.55)?;
        let mapped = driver.red(&illuminated, &meshes, &paints, &copies).await?;
        assert!(mapped[center].is_finite() && mapped[center] > mapped[center + 72]);
        trace(
            backend,
            format!(
                "mapped {curve:?} {:.5} {:.5}",
                mapped[center],
                mapped[center + 72]
            ),
        );
        let mut ink = copies;
        for part in &mut ink {
            part.tint = [0.015, 0.012, 0.014, 0.];
        }
        let plain = driver.red(&illuminated, &meshes, &paints, &ink).await?;
        illuminated.camera.base.points = illuminated
            .camera
            .base
            .points
            .with_pigment_response(1., 0.8, 0.5, 1.)?;
        let dense = driver.red(&illuminated, &meshes, &paints, &ink).await?;
        for part in &mut ink {
            part.tint[3] = -2.;
        }
        let mark = driver.red(&illuminated, &meshes, &paints, &ink).await?;
        trace(
            backend,
            format!(
                "dense pigment {:.5} {:.5} {:.5}",
                plain[center], dense[center], mark[center]
            ),
        );
        assert!(dense[center] < plain[center] && mark[center] <= dense[center]);
        let mut backdrop = copies;
        for instance in &mut backdrop {
            instance.tint[3] = -1.;
        }
        let exempt = driver
            .red(&illuminated, &meshes, &paints, &backdrop)
            .await?;
        assert!((exempt[center] - before[center]).abs() < 0.002);
        let original = illuminated.camera.base.points;
        illuminated.camera.base.points = original.with_reflectance([0.08, 0.12, 0.18], 0., true)?;
        let low = driver.red(&illuminated, &meshes, &paints, &copies).await?;
        illuminated.camera.base.points = original.with_reflectance([0.48, 0.52, 0.58], 0., true)?;
        let high = driver.red(&illuminated, &meshes, &paints, &copies).await?;
        assert!(high[center + 72] > low[center + 72] + 0.01);
        trace(
            backend,
            format!(
                "ambient response {:.5} {:.5}",
                low[center + 72],
                high[center + 72]
            ),
        );
        illuminated.camera.base.points =
            illuminated
                .camera
                .base
                .points
                .with_color_response(0.25, 0.5, [0.65, 0.88, 1.])?;
        let adapted = driver.red(&illuminated, &meshes, &paints, &copies).await?;
        assert!(adapted[center].is_finite());
        let opaque = illuminated.camera.base.points;
        let mut dense_panels = copies;
        for (i, panel) in dense_panels.iter_mut().enumerate() {
            panel.tint[3] = if i == 65 { -3. } else { -5. };
        }
        illuminated.camera.base.points = opaque.with_translucency(1., 1., [1.; 3])?;
        let thin = driver.red(&illuminated, &meshes, &paints, &copies).await?;
        let marks = driver
            .red(&illuminated, &meshes, &paints, &dense_panels)
            .await?;
        assert!(thin.iter().zip(&adapted).any(|(a, b)| (a - b).abs() > 0.02));
        assert_eq!(
            thin,
            driver.red(&illuminated, &meshes, &paints, &copies).await?
        );
        illuminated.camera.base.points = opaque.with_translucency(0.25, 1., [1.; 3])?;
        let lower = driver
            .red(&illuminated, &meshes, &paints, &dense_panels)
            .await?;
        assert_eq!(marks[center + 72], lower[center + 72]);
        trace(
            backend,
            format!(
                "substrate {:.5} {:.5} {:.5}",
                adapted[center + 72],
                thin[center + 72],
                marks[center + 72]
            ),
        );
        // Adjacent diffuse and unlit backdrops both expose the sheet.
        let mut banks = copies;
        for (i, panel) in banks.iter_mut().enumerate() {
            panel.tint[3] = if i == 65 { -6. } else { -7. };
        }
        illuminated.camera.base.points = opaque.with_reserves(1.2, [1.; 3])?;
        let paper = driver.red(&illuminated, &meshes, &paints, &banks).await?;
        illuminated.camera.base.points = opaque.with_reserves(1.2, [0.03, 0.08, 0.16])?;
        let dim = driver.red(&illuminated, &meshes, &paints, &banks).await?;
        assert!(paper[center + 72] > dim[center + 72] + 0.12);
        assert_eq!(
            dim,
            driver.red(&illuminated, &meshes, &paints, &banks).await?
        );
        trace(
            backend,
            format!("reserve {:.5} {:.5}", paper[center + 72], dim[center + 72]),
        );
        // Move a diffuse panel to the left edge. An unlit panel in the
        // interior should retain its value as the wash expands.
        let mut margins = banks;
        for panel in &mut margins[..65] {
            panel.transform = panel.transform.with_translation([-1.5, 0., 0.])?;
        }
        let edge = [0.31, 0.38, 0.57];
        illuminated.camera.base.points = opaque.with_backdrop(1., 0., edge)?;
        let narrow = driver.red(&illuminated, &meshes, &paints, &margins).await?;
        illuminated.camera.base.points = opaque.with_backdrop(1., 1., edge)?;
        let expanded = driver.red(&illuminated, &meshes, &paints, &margins).await?;
        assert_eq!(
            expanded,
            driver.red(&illuminated, &meshes, &paints, &margins).await?
        );
        assert_eq!(narrow[center + 72], expanded[center + 72]);
        let change = narrow
            .iter()
            .zip(&expanded)
            .map(|(a, b)| a - b)
            .fold(0_f32, f32::max);
        assert!(change > 0.05, "edge difference {change}");
        trace(
            backend,
            format!("backdrop {:.5} {:.5}", change, expanded[center + 72]),
        );
        illuminated.camera.base.points = original.with_curve(None, 1.)?;
        assert_eq!(
            before,
            driver.red(&illuminated, &meshes, &paints, &copies).await?
        );
    }
    // A pair of rectangles on clear paper. Wet edges should transfer
    // pigment at their silhouettes but not through a protected panel.
    let mut wet = view;
    wet.camera.base.points = WatercolorPointLights::default().with_wet_edges(1.)?;
    let fluid = driver.red(&wet, &meshes, &paints, &copies).await?;
    assert!(paged.iter().zip(&fluid).any(|(a, b)| (a - b).abs() > 0.001));
    let mut dry = copies;
    for obj in &mut dry {
        obj.tint[3] = -3.;
    }
    let marked = driver.red(&wet, &meshes, &paints, &dry).await?;
    assert!(marked[center].is_finite());
    assert!(
        fluid
            .iter()
            .zip(&marked)
            .any(|(a, b)| (a - b).abs() > 0.001)
    );
    wet.camera.base.points = wet.camera.base.points.with_wet_edges(0.)?;
    assert_eq!(paged, driver.red(&wet, &meshes, &paints, &copies).await?);
    let mut old_tag = dry;
    for item in &mut old_tag {
        item.tint[3] = -1.;
    }
    assert_eq!(
        driver.red(&wet, &meshes, &paints, &dry).await?,
        driver.red(&wet, &meshes, &paints, &old_tag).await?
    );
    // Paper coverage is anchored to the sheet and cannot alter the centre.
    let mut paper = view;
    paper.camera.base.points =
        WatercolorPointLights::default().with_paper_margin(1., [0.34, 0.5, 0.76])?;
    let border = driver.red(&paper, &meshes, &paints, &copies).await?;
    assert_eq!(border[center], paged[center]);
    assert!(
        border[..192]
            .iter()
            .zip(&paged)
            .any(|(a, b)| (a - b).abs() > 0.05)
    );
    assert_eq!(border, driver.red(&paper, &meshes, &paints, &copies).await?);
    for banks in [false, true] {
        let mut wider = view;
        wider.camera.base.points = WatercolorPointLights::default().with_wicking(18., banks)?;
        let transfer = driver.red(&wider, &meshes, &paints, &copies).await?;
        assert!(
            fluid
                .iter()
                .zip(&transfer)
                .any(|(a, b)| (a - b).abs() > 0.001)
        );
        assert_eq!(
            transfer,
            driver.red(&wider, &meshes, &paints, &copies).await?
        );
    }
    paper.camera.base.points =
        WatercolorPointLights::default().with_broken_margin(1., [0.7, 0.6, 0.5])?;
    let sparse = driver.red(&paper, &meshes, &paints, &copies).await?;
    assert_eq!(sparse[center], paged[center]);
    assert!(
        sparse[..192]
            .iter()
            .zip(&paged)
            .any(|(a, b)| (a - b).abs() > 0.01)
    );
    assert_ne!(sparse, border);

    // A shallow step within the world-space radius. Changing the lower
    // panel's mask must affect only the strip beside the upper panel.
    let mut step = [copies[0]; 2];
    step[1].transform = step[1].transform.with_translation([1., 0.12, 0.])?;
    let dark = driver.red(&view, &meshes, &paints, &step).await?;
    step[0].tint[3] = 0.;
    let flat = driver.red(&view, &meshes, &paints, &step).await?;
    let at = |x: usize| 42 * 192 + x;
    assert!(
        dark[at(58)] < flat[at(58)] - 0.01,
        "missing contact {} {}",
        dark[at(58)],
        flat[at(58)]
    );
    assert_eq!(dark[at(43)], flat[at(43)]);
    step[0].tint[3] = 1.;
    step[1].transform = step[1].transform.with_translation([1., 1., 0.])?;
    let gap = driver.red(&view, &meshes, &paints, &step).await?;
    assert_eq!(gap[at(58)], flat[at(58)]);
    trace(
        backend,
        format!("contact {:.5} flat {:.5}", dark[at(58)], flat[at(58)]),
    );
    trace(
        backend,
        format!(
            "instance page {:.5} {:.5}",
            paged[42 * 192 + 60],
            paged[42 * 192 + 132]
        ),
    );
    driver.finish(&mut meshes)?;
    Ok(())
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn instance_tint_and_transform_cross_a_page() -> PipelineResult<()> {
    #[cfg(feature = "vulkan")]
    pollster::block_on(verify_instances("vulkan"))?;
    #[cfg(all(windows, feature = "d3d12"))]
    pollster::block_on(verify_instances("d3d12"))?;
    Ok(())
}
