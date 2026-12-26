#![cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
//! Check the standard frame API including transparency, camera cuts and page transfers.
#[path = "../examples/support/output_assets.rs"]
mod output_assets;
#[path = "../../sashiko-renderer/tests/support/frame_canvas.rs"]
mod shaders;
#[path = "../../sashiko-renderer/examples/support/validation.rs"]
mod validation;

use sashiko_renderer_pbr::{
    PipelineResult, Renderer,
    core::runtime::RuntimeConfig,
    material::{AlphaMode, Materials, graph},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::output::SdrOutput,
    pbr::{PbrVertex, Projection, Sun, ViewInput},
    pipeline::{SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, IDENTITY, ViewId},
    world::{BLOCK_SIZE, Material, Plant, Visibility, WorldPage, WorldPrograms, WorldView},
};
use std::time::Duration;

const SIDE: u32 = 128;
const TREE: Plant = Plant {
    root: [0., -0.7, 0.65],
    height: 1.4,
    half_width: 0.36,
    wind: 0.,
    range: 100.,
    material: Material::Evergreen,
    albedo: [0., 1., 0.],
    cluster: None,
};
fn camera(x: f32) -> PipelineResult<ViewInput> {
    let mut m = IDENTITY;
    m[3][0] = -x;
    Ok(ViewInput::new(
        m,
        [x, 0., -1.],
        [0., 0., 1.],
        [1., 2.],
        Projection::Orthographic,
    )?)
}
fn exercise(backend: RuntimeConfig, technique: Technique) -> PipelineResult<()> {
    let view = CameraView {
        id: ViewId(0),
        extent: [SIDE; 2],
        camera: camera(0.)?,
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 2,
        retired_mesh_versions: 0,
    })?;
    let mut mats = Materials::default();
    let p = graph::Material::dielectric()
        .base_color([0., 0., 0.])
        .emission_nits([1., 0., 0.])
        .with_coverage(graph::Coverage {
            double_sided: true,
            mode: AlphaMode::Blend,
            opacity: graph::Scalar::from(0.5),
            ..Default::default()
        });
    let red = mats.create_pbr(p, &[])?;
    let mut glass = |z| -> PipelineResult<_> {
        let vertices = [[-1., -1., z], [1., -1., z], [1., 1., z], [-1., 1., z]]
            .map(|p| PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap());
        let mesh = meshes.create(MeshData::surface(&vertices, &[0, 1, 2, 2, 3, 0])?)?;
        Ok(RenderObject::new(mesh, red))
    };
    let glass = [glass(0.15)?, glass(0.95)?];
    let format = backend.shader_format();
    let read = |name: &str| -> PipelineResult<_> {
        Ok(std::fs::read(
            output_assets::root()
                .join(format.asset_directory())
                .join(format!("{name}.{}", format.extension())),
        )?)
    };
    let assets = SceneAssets::new(&mut meshes, &mut mats, &glass)
        .with_pbr_shaders(output_assets::pbr(backend)?)
        .with_output_programs(output_assets::load(backend, SdrOutput::capture(false))?)
        .with_frame_canvas(shaders::load(backend, false, true)?)
        .with_world_programs(WorldPrograms::import(format, read)?);
    let mut renderer = Renderer::headless_with_programs(
        backend,
        view,
        StandardConfig::new(view.extent),
        GeometryPrograms::import(technique, format, false, read)?,
        assets,
        1.try_into()?,
        |_| Ok(()),
    )?;
    let mut page = WorldPage::default();
    page.set(0, Some(TREE))?;
    let sun = Sun::from_lux([0., 1., 0.], [1.; 3], 10.)?;
    let draw = |r: &mut Renderer,
                page: &WorldPage,
                visibility,
                detail_pixels,
                objects: &[RenderObject]|
     -> PipelineResult<Vec<u8>> {
        let mut frame = r.begin_frame()?;
        frame.set_world(
            page,
            WorldView {
                visibility,
                detail_pixels,
                ..Default::default()
            },
        )?;
        frame.draw_scene(SceneInput::new(&meshes, &mats, objects).with_sun(sun), 1.)?;
        let ticket = frame.capture()?;
        let mut buf = vec![0; (SIDE * SIDE * 4) as usize];
        assert!(r.read_capture(&ticket, &mut buf, Duration::from_secs(15))?);
        Ok(buf)
    };
    let green = draw(&mut renderer, &page, Visibility::Frustum, 2., &[])?;
    let front = draw(&mut renderer, &page, Visibility::HiZ, 2., &glass[..1])?;
    let behind = draw(&mut renderer, &page, Visibility::HiZ, 2., &glass[1..])?;
    let mut covered = 0;
    for ((tree, near), far) in green
        .as_chunks::<4>()
        .0
        .iter()
        .zip(front.as_chunks::<4>().0.iter())
        .zip(behind.as_chunks::<4>().0.iter())
    {
        if tree[1] > 128 {
            covered += 1;
            assert!(
                near[0] > 64 && near[1] > 64 && near[1] < tree[1],
                "{technique:?}: missing foreground blend {near:?} over {tree:?}"
            );
            assert_eq!(
                far, tree,
                "{technique:?}: background glass leaked through plant"
            );
        } else if tree[1] == 0 {
            assert!(near[0] > 64 && far[0] > 64);
        }
    }
    assert!(covered > 0);
    // Approach the threshold from the detailed side. A cut must invalidate even
    // invisible entries. Bulk uploads must leave the unchanged tree alone.
    if technique == Technique::ForwardPlus {
        let threshold = TREE.half_width * SIDE as f32 * 0.5;
        let mut reference = None;
        for mode in [Visibility::Cpu, Visibility::Frustum, Visibility::HiZ] {
            renderer.cut_camera(camera(0.)?)?;
            let fresh = draw(&mut renderer, &page, mode, threshold, &[])?;
            draw(&mut renderer, &page, mode, 2., &[])?;
            let detailed = draw(&mut renderer, &page, mode, threshold, &[])?;
            assert!(fresh != detailed);
            let (cpu_fresh, cpu_detailed) =
                reference.get_or_insert_with(|| (fresh.clone(), detailed.clone()));
            assert!(fresh == *cpu_fresh && detailed == *cpu_detailed);
            renderer.cut_camera(camera(5.)?)?;
            let hidden = draw(&mut renderer, &page, mode, threshold, &[])?;
            assert!(hidden.as_chunks::<4>().0.iter().all(|pixel| pixel[1] == 0));
            renderer.set_camera(camera(0.)?);
            assert!(
                draw(&mut renderer, &page, mode, threshold, &[])? == fresh,
                "{mode:?}: stale history after cut"
            );
            // Changing another slot in this block invalidates its prior decision.
            draw(&mut renderer, &page, mode, 2., &[])?;
            page.set(
                1,
                Some(Plant {
                    root: [10., -0.7, 0.65],
                    ..TREE
                }),
            )?;
            assert!(draw(&mut renderer, &page, mode, threshold, &[])? == fresh);
            page.set(1, None)?;
            for count in [8, 9] {
                draw(&mut renderer, &page, mode, 2., &[])?;
                for i in 1..=count {
                    page.set(
                        i * BLOCK_SIZE,
                        Some(Plant {
                            root: [10. + (i as f32), -0.7, 0.65],
                            ..TREE
                        }),
                    )?;
                }
                assert!(
                    draw(&mut renderer, &page, mode, threshold, &[])? == detailed,
                    "{mode:?}: unrelated edits to {count} blocks changed LOD"
                );
                for i in 1..=count {
                    page.set(i * BLOCK_SIZE, None)?;
                }
                draw(&mut renderer, &page, mode, threshold, &[])?;
            }
        }
        let (fresh, detailed) = reference.unwrap();
        // The two GPU modes share history. CPU and GPU must not resurrect
        // decisions left behind before a switch to the other processor.
        for mode in [
            Visibility::Cpu,
            Visibility::Frustum,
            Visibility::Cpu,
            Visibility::HiZ,
        ] {
            assert!(draw(&mut renderer, &page, mode, threshold, &[])? == fresh);
            draw(&mut renderer, &page, mode, 2., &[])?;
        }
        assert!(draw(&mut renderer, &page, Visibility::Frustum, threshold, &[])? == detailed);
    }
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    mats.clear(&mut rt)?;
    validation::check_validation(rt)
}
fn compare(backend: RuntimeConfig) -> PipelineResult<()> {
    for technique in [Technique::ForwardPlus, Technique::VisibilityBuffer] {
        exercise(backend, technique)?;
    }
    Ok(())
}
#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU"]
fn vulkan_world_scene() -> PipelineResult<()> {
    compare(RuntimeConfig::Vulkan(Default::default()))
}
#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU"]
fn d3d12_world_scene() -> PipelineResult<()> {
    compare(RuntimeConfig::D3D12(Default::default()))
}
