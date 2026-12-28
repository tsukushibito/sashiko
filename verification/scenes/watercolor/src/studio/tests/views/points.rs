//! A single plate covers the image. Probe the range and the normal
//! response without interference from edges, paper texture, or shadows.
use super::*;
use sashiko_renderer::camera::{Camera, Projection};
use sashiko_renderer_watercolor::{WatercolorPointLight, WatercolorPointLights};

pub(super) fn pair(x: f32, z: f32) -> PipelineResult<WatercolorPointLights> {
    let a = WatercolorPointLight {
        position: [x, 40.5, z],
        color: [1., 0.25, 0.],
        radius: 46.,
        intensity: 2.,
    };
    let mut lights = [WatercolorPointLight { intensity: 0., ..a }; WatercolorPointLights::CAPACITY];
    lights[0] = a;
    *lights.last_mut().unwrap() = WatercolorPointLight {
        position: [148.5, 40.5, z],
        intensity: 1.,
        ..a
    };
    Ok(WatercolorPointLights::new(&lights)?)
}

pub(super) async fn verify_lights(backend: Backend<'_>) -> PipelineResult<()> {
    let size = [192, 80];
    let base = Camera::new(
        [
            [2. / 192., 0., 0., 0.],
            [0., 2. / 80., 0., 0.],
            [0., 0., 0.01, 0.],
            [-1., -1., -0.01, 1.],
        ],
        [0.; 3],
        [0., 0., 1.],
        [1., 101.],
        Projection::Orthographic,
    )?;
    let mut view = strokes::camera(size, base);
    view.camera.light.direction = [0., 0., 1.];
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 0,
    })?;
    let vertices = [[0., 0.], [192., 0.], [192., 80.], [0., 80.]].map(|[x, y]| {
        SurfaceVertex::new([x, y, 50.], [0., 0., -1.], [1., 0., 0., -1.], [0.; 2]).unwrap()
    });
    let mesh = meshes.create(MeshData::surface(&vertices, &[0, 2, 1, 0, 3, 2])?)?;
    let mut paints = WatercolorMaterials::default();
    let plate = [Instance::<Extras>::new(
        mesh,
        paints.insert(WatercolorMaterial::new([0.25; 3])),
    )];
    let mut driver = prepare(backend, &mut meshes, 1, &[view]).await?;
    let mut draw = async |points| -> PipelineResult<Vec<f32>> {
        view.camera.points = points;
        driver.red(&view, &meshes, &paints, &plate).await
    };
    let dark = draw(Default::default()).await?;
    let front = draw(pair(44.5, 38.)?).await?;
    let shifted = draw(pair(22.5, 38.)?).await?;
    let behind = draw(pair(44.5, 62.)?).await?;
    let off = draw(Default::default()).await?;
    driver.finish(&mut meshes)?;
    let at = |x: usize| 40 * 192 + x;
    let gain = |x| front[at(x)] - dark[at(x)];
    let samples = [44, 60, 76, 96, 148].map(gain);
    trace(backend, format!("point source response {samples:?}"));
    assert!(gain(44) > gain(148) && gain(148) > 0.1);
    assert!(gain(44) > gain(60) && gain(60) > gain(76) && gain(76) > 0.);
    assert!(gain(96).abs() < 0.001);
    assert!(shifted[at(22)] > shifted[at(44)]);
    assert_eq!(shifted[at(148)], front[at(148)]);
    assert!(behind.iter().zip(&dark).all(|(a, b)| (a - b).abs() < 0.001));
    assert_eq!(dark, off);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native adapter and reviewed watercolor stages"]
fn point_sources_at_both_ends_of_the_array_light_only_the_facing_side() -> PipelineResult<()> {
    #[cfg(feature = "vulkan")]
    pollster::block_on(verify_lights("vulkan"))?;
    #[cfg(all(windows, feature = "d3d12"))]
    pollster::block_on(verify_lights("d3d12"))?;
    Ok(())
}
