//! Pixel-sized moving strokes and a hard crease, before display encoding.
use super::*;
use sashiko_renderer::{
    camera::{Camera, Projection},
    geometry::Transform,
};

pub(super) fn camera(extent: [u32; 2], base: Camera) -> CameraView<WatercolorCamera> {
    let mut camera = WatercolorCamera::new(base);
    camera.light.direction = [0., 0., -1.];
    for i in 0..crate::settings::EFFECTS.len() {
        *crate::settings::gain(&mut camera.settings, i) = 0.;
    }
    camera.settings.paper = [1.; 3];
    CameraView {
        id: ViewId(1),
        extent,
        camera,
    }
}

impl<E: 'static, C: Copy + 'static> Views<E, C> {
    pub(super) async fn red(
        &mut self,
        view: &CameraView<C>,
        meshes: &Meshes,
        paints: &WatercolorMaterials,
        objects: &[Instance<E>],
    ) -> PipelineResult<Vec<f32>> {
        let scene = Geometry::new(meshes, paints, objects);
        self.renderer.prepare_scene(self.group, scene)?;
        let mut frame = self.renderer.begin_frame(&mut self.pool)?;
        let images = frame.draw_scene(view, scene)?;
        let read = frame.graph().readback_image(CAPTURE, images.color)?;
        let sent = frame.submit(&mut self.runtime)?;
        let mut result = crate::completed(&mut self.runtime, sent.id()).await?;
        let [w, h] = view.extent;
        let mut pixels = vec![0; (w * h * 8) as usize];
        result.readback_into(read, &mut pixels)?;
        Ok(pixels
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| {
                let value = half::f16::from_le_bytes([p[0], p[1]]).to_f32();
                assert!((0.0..=1.0).contains(&value));
                value
            })
            .collect())
    }

    pub(super) fn finish(mut self, meshes: &mut Meshes) -> PipelineResult<()> {
        self.renderer.clear(&mut self.runtime)?;
        meshes.release_gpu(&mut self.runtime)?;
        self.runtime.collect_released_images()?;
        #[cfg(not(target_arch = "wasm32"))]
        validation(self.runtime)?;
        Ok(())
    }
}

pub(super) async fn diffusion(backend: Backend<'_>, size: [u32; 2]) -> PipelineResult<()> {
    let [w, h] = size.map(|i| i as f32);
    let ortho = |far: f32| {
        Camera::new(
            [
                [2. / w, 0., 0., 0.],
                [0., 2. / h, 0., 0.],
                [0., 0., 1. / (far - 1.), 0.],
                [-1., -1., -1. / (far - 1.), 1.],
            ],
            [0.; 3],
            [0., 0., 1.],
            [1., far],
            Projection::Orthographic,
        )
    };
    let mut view = camera(size, ortho(512.)?);
    view.camera.settings.bleeding = 1.;
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 0,
    })?;
    let vertices = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|[x, y]| {
        SurfaceVertex::new([x, y, 0.], [0., 0., -1.], [1., 0., 0., -1.], [x, y]).unwrap()
    });
    let mesh = meshes.create(MeshData::surface(&vertices, &[0, 2, 1, 0, 3, 2])?)?;
    let mut driver = prepare(backend, &mut meshes, 3, &[view]).await?;
    let mut paints = WatercolorMaterials::default();
    let mut back = Instance::<Extras>::new(mesh, MaterialSlot::fresh());
    let mut front = Instance::<Extras>::new(mesh, MaterialSlot::fresh());
    let rect = |x, y, a, b, z| Transform::new([[a, 0., 0., x], [0., b, 0., y], [0., 0., 1., z]]);
    let mut draw = async |bounds: [f32; 4], wet: [f32; 2], z: [f32; 2]| -> PipelineResult<_> {
        view.camera.camera = ortho(if z[1] > 512. { 100_000. } else { 512. })?;
        let [x, y, a, b] = bounds;
        front.transform = rect(x, y, a, b, z[0])?;
        back.transform = rect(0., 0., w, h, z[1])?;
        for (slot, color, amount) in [(front.material, 0., wet[0]), (back.material, 1., wet[1])] {
            let mut m = WatercolorMaterial::new([color; 3]);
            m.density = 2.;
            m.wetness = amount;
            paints.bind(slot, m);
        }
        driver.red(&view, &meshes, &paints, &[back, front]).await
    };
    let index = |x: usize, y: usize| y * size[0] as usize + x;
    let edge = [0., 0., 128., h];
    let mut dry = Vec::new();
    for depths in [[7., 9.], [259.06, 259.10], [70_000., 70_002.]] {
        let pixels = draw(edge, [0., 1.], depths).await?;
        dry.push((pixels[index(127, 32)], pixels[index(128, 32)]));
    }
    let mut ramp = Vec::new();
    for wet in [0., 1. / 255., 0.5, 1.] {
        let pixels = draw(edge, [wet, 1.], [7., 9.]).await?;
        ramp.push((pixels[index(127, 32)], pixels[index(129, 32)]));
    }
    let mut lines = Vec::new();
    for wet in [0.24, 1.] {
        for vertical in [true, false] {
            let mut samples = [0.; 2];
            for (phase, sample) in samples.iter_mut().enumerate() {
                let x = 64 + phase;
                let y = 24 + phase;
                let rect = if vertical {
                    [x as f32, 0., 1., h]
                } else {
                    [0., y as f32, w, 1.]
                };
                let pixels = draw(rect, [wet, 0.], [7., 9.]).await?;
                *sample = pixels[index(x, y)];
            }
            lines.push(samples);
        }
    }
    let mut wet_ink = WatercolorMaterial::new([0.; 3]);
    wet_ink.density = 2.;
    wet_ink.wetness = 1.;
    let mut damp = Instance::new(mesh, paints.insert(wet_ink));
    let mut dry_ink = paints.get(damp.material)?.clone();
    dry_ink.wetness = 0.;
    paints.bind(front.material, dry_ink);
    // A single-pixel stroke surrounded by more distant paper on both
    // sides should retain at least half its coverage along the short axis.
    let mut faintest = 0_f32;
    for gain in [1., 2.] {
        let mut warped = view;
        warped.camera.settings.tremor = gain;
        warped.camera.settings.distortion = gain;
        for (vertical, length) in [(true, size[1]), (false, size[0])] {
            for p in 16..48 {
                front.transform = if vertical {
                    rect(p as f32, 0., 1., h, 7.)?
                } else {
                    rect(0., p as f32, w, 1., 7.)?
                };
                let pixels = driver
                    .red(&warped, &meshes, &paints, &[back, front])
                    .await?;
                for q in 4..length as usize - 4 {
                    let i = if vertical { index(p, q) } else { index(q, p) };
                    faintest = faintest.max(pixels[i]);
                }
            }
        }
    }
    // Wet and dry ink meet on one surface. Avoid importing a wet neighbour's
    // change across the mask boundary, even within a single reduced block.
    let mut split = Vec::new();
    for y in [32, 33] {
        front.transform = rect(0., 0., 128., y as f32, 7.)?;
        damp.transform = rect(0., y as f32, 128., h - y as f32, 7.)?;
        let pixels = driver
            .red(&view, &meshes, &paints, &[back, front, damp])
            .await?;
        split.push((pixels[index(127, y - 1)], pixels[index(127, y)]));
    }
    driver.finish(&mut meshes)?;
    trace(
        backend,
        format!("{size:?} dry {dry:?}, ramp {ramp:?}, lines {lines:?}, split {split:?}"),
    );
    trace(backend, format!("{size:?} faintest dry stroke {faintest}"));
    assert!(faintest <= 0.51, "lost a thin stroke under distortion");
    for (dry, damp) in split {
        assert!(dry < 0.001 && damp > 0.1, "wetness boundary {dry} {damp}");
    }
    for [a, b] in lines {
        assert!(
            a > 0.08 && b > 0.08 && (a - b).abs() < 0.025,
            "stroke phases {a} {b}"
        );
    }
    for (ink, paper) in dry {
        assert!(ink < 0.001 && paper > 0.999, "dry boundary {ink} {paper}");
    }
    assert!(ramp[1].0 < 0.01 && ramp[1].1 > 0.99);
    assert!(ramp[3].0 > 0.2 && ramp[3].1 < 0.8);
    assert!(
        ramp.windows(2)
            .all(|p| p[0].0 <= p[1].0 && p[0].1 >= p[1].1)
    );
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn small_strokes_preserve_coverage_depth_and_wetness() -> PipelineResult<()> {
    for size in [[256, 64], [257, 65]] {
        #[cfg(feature = "vulkan")]
        pollster::block_on(diffusion("vulkan", size))?;
        #[cfg(all(windows, feature = "d3d12"))]
        pollster::block_on(diffusion("d3d12", size))?;
    }
    Ok(())
}

pub(super) async fn crease(backend: Backend<'_>) -> PipelineResult<()> {
    // Two panels sharing an edge, with separate normals and tangents.
    let mut vertices = Vec::new();
    for sign in [-1_f32, 1.] {
        let [left, right] = if sign < 0. { [-0.3, 0.] } else { [0., 0.3] };
        for (x, y) in [(left, -0.9), (right, -0.9), (right, 0.9), (left, 0.9)] {
            vertices.push(SurfaceVertex::new(
                [x, y, 0.5 + f32::abs(x) * 4. / 3.],
                [sign * 0.8, 0., -0.6],
                [0.6, 0., sign * 0.8, -1.],
                [x / 0.6 + 0.5, (y + 0.9) / 1.8],
            )?);
        }
    }
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 0,
    })?;
    let mesh = meshes.create(MeshData::surface(
        &vertices,
        &[0, 2, 1, 0, 3, 2, 4, 6, 5, 4, 7, 6],
    )?)?;
    let mut paints = WatercolorMaterials::default();
    let objects = [Instance::<Extras>::new(
        mesh,
        paints.insert(WatercolorMaterial::new([0.75, 0.22, 0.11])),
    )];
    let mut view = camera(
        [256, 64],
        Camera::new(
            [
                [4., 0., 0., 0.],
                [0., 4., 0., 0.],
                [0., 0., 1.125, 1.],
                [0., 0., 3.375, 4.],
            ],
            [0., 0., -4.],
            [0., 0., 1.],
            [1., 9.],
            Projection::Perspective,
        )?,
    );
    view.camera.light.direction = [0.8, 0., -0.6];
    let mut driver = prepare(backend, &mut meshes, 1, &[view]).await?;
    let mut missing = Vec::new();
    let mut paintings = Vec::new();
    for tremor in [0., 1., 2.] {
        view.camera.settings.tremor = tremor;
        view.camera.settings.view = WatercolorView::Depth;
        let depth = driver.red(&view, &meshes, &paints, &objects).await?;
        let center = depth.as_chunks::<256>().0[8..56]
            .iter()
            .flat_map(|row| &row[120..136]);
        missing.push(center.filter(|&&z| z == 1.).count());
        view.camera.settings.view = WatercolorView::Painting;
        paintings.push(driver.red(&view, &meshes, &paints, &objects).await?);
    }
    view.camera.settings.view = WatercolorView::Wash;
    view.camera.settings.tremor = 0.;
    let mut colors = Vec::new();
    for x in [0., -2.] {
        view.camera.camera = Camera::new(
            [
                [0.25, 0., 0., 0.],
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [-0.25 * x, 0., 0., 1.],
            ],
            [x, 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            Projection::Orthographic,
        )?;
        let pixels = driver.red(&view, &meshes, &paints, &objects).await?;
        colors.push(pixels[32 * 256 + (128. - 32. * x) as usize]);
    }
    driver.finish(&mut meshes)?;
    trace(
        backend,
        format!("missing at fold {missing:?}, panned wash {colors:?}"),
    );
    assert_eq!(missing, [0, 0, 0]);
    assert!(
        paintings[0] != paintings[1],
        "tremor should still affect contours"
    );
    for image in paintings {
        for row in &image.as_chunks::<256>().0[8..56] {
            assert!(
                row[120..136].iter().all(|&r| r < 0.8),
                "paper exposed inside fold"
            );
        }
    }
    assert_eq!(colors, [0.75, 0.75]);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn hard_edges_stay_closed_and_parallel_view_rays_stay_parallel() -> PipelineResult<()> {
    #[cfg(feature = "vulkan")]
    pollster::block_on(crease("vulkan"))?;
    #[cfg(all(windows, feature = "d3d12"))]
    pollster::block_on(crease("d3d12"))?;
    Ok(())
}
