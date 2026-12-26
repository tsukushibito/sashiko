//! A film background consumes coverage before the temporal pass reuses alpha.
use super::*;
use sashiko_renderer_pbr::{
    RenderScale,
    core::graph::ImageDesc,
    passes::{
        output::{CameraDisplay, ExposureMode, FilmOutput, FilmProgram, SdrOutput},
        temporal::{CLOUD_MODULE, MODULE, MOTION_MODULE, TemporalPrograms},
    },
    pipeline::AssetPreparation,
};

fn check(backend: RuntimeConfig) -> PipelineResult<()> {
    // Homogeneous scaling must leave linear eye depth and raster position unchanged.
    let extent = [34, 18];
    let camera = CameraView {
        id: ViewId(0),
        extent,
        camera: ViewInput::new(
            [
                [2., 0., 0., 0.],
                [0., 2., 0., 0.],
                [0., 0., 4., 2.],
                [0., 0., -4., 0.],
            ],
            [0.; 3],
            [0., 0., 1.],
            [1., 2.],
            Projection::Perspective,
        )?,
    };
    let format = backend.shader_format();
    let read = |name: &str| {
        std::fs::read(
            output_assets::root()
                .join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )
    };
    for display in [false, true] {
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 0,
        })?;
        let mut materials = Materials::default();
        let mut config = StandardConfig::new(extent);
        config.clear_color = [0.; 4];
        config.display = display.then_some(CameraDisplay {
            mode: ExposureMode::Fixed(0.),
            ..Default::default()
        });
        let assets = SceneAssets::new(&mut meshes, &mut materials, &[])
            .with_frame_canvas(frame_canvas::load(backend, true, true)?)
            .with_pbr_shaders(output_assets::pbr(backend)?)
            .with_output_programs(output_assets::load(backend, SdrOutput::capture(false))?)
            .with_display_programs(display::neutral(backend)?)
            .with_film_program(FilmProgram::import(format, &read(FilmProgram::MODULE)?)?)
            .with_temporal_programs(TemporalPrograms::import(
                format,
                &read(MOTION_MODULE)?,
                &read(CLOUD_MODULE)?,
                &read(MODULE)?,
            )?)
            .with_render_scale(RenderScale::percent(50)?);
        let mut renderer =
            Renderer::headless_configured(backend, camera, config, assets, 1.try_into()?, |_| {
                Ok(())
            })?;
        let desc = ImageDesc::rgba8(1, 1);
        renderer.prepare_texture("sky", desc, 1)?;
        let (id, sky) = renderer.upload_texture("sky", desc, &[255, 0, 0, 255])?;
        let started = std::time::Instant::now();
        while !renderer.poll_texture_upload(id)? {
            assert!(started.elapsed() < Duration::from_secs(15));
            std::thread::yield_now();
        }
        for linear in [false, false, true, false] {
            let mut frame = if linear {
                renderer.begin_linear_frame()?
            } else {
                renderer.begin_frame()?
            };
            frame.draw_film(
                SceneInput::new(&meshes, &materials, &[]),
                FilmOutput {
                    sky: sky.snapshot(),
                    ray_corner: [-1., -1., 1.],
                    ray_step_x: [2. / 17., 0., 0.],
                    ray_step_y: [0., 2. / 9., 0.],
                    filter_backdrop: true,
                    light_scale: 0.25,
                    sensor: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                },
            )?;
            let capture = if linear {
                frame.capture_linear()?
            } else {
                frame.capture()?
            };
            let [w, h] = capture.extent();
            assert_eq!([w, h], if linear { [17, 9] } else { extent });
            let mut bytes = vec![0; (w * h * if linear { 8 } else { 4 }) as usize];
            assert!(renderer.read_capture(&capture, &mut bytes, Duration::from_secs(15))?);
            if linear {
                assert!(
                    bytes
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .all(|p| *p == [0, 52, 0, 0, 0, 0, 0, 60])
                );
            } else {
                for &[r, g, b, a] in bytes.as_chunks::<4>().0 {
                    assert!(
                        (135..=139).contains(&r) && [g, b, a] == [0, 0, 255],
                        "display {display}, {r} {g} {b} {a}"
                    );
                }
            }
        }
        drop(sky);
        validation::check_validation(renderer.into_runtime()?)?;
    }
    Ok(())
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires Vulkan"]
fn vulkan_temporal_film() -> PipelineResult<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires D3D12"]
fn d3d12_temporal_film() -> PipelineResult<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
