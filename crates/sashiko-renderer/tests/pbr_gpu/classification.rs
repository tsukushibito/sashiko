//! The first and last visible surfaces share a tile and hash to the same
//! bin. Hidden groups must contribute zero workgroups, including on odd extents.
use sashiko_renderer::{
    PipelineResult,
    material::{Materials, graph},
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::pbr::PbrShaderAssets,
    pbr::{PbrVertex, Projection, Transform, ViewInput},
    pipeline::{CameraGroup, RendererSetup, SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    techniques::{GeometryPrograms, Technique},
    view::{CameraView, IDENTITY, ViewId},
};
use sashiko_renderer_core::{graph::ImageDesc, runtime::RuntimeConfig};
use std::{path::Path, time::Duration};

fn exercise(backend: RuntimeConfig) -> PipelineResult<()> {
    const W: usize = 13;
    const H: usize = 9;
    let view = CameraView {
        id: ViewId(0),
        extent: [W as _, H as _],
        camera: ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            Projection::Orthographic,
        )?,
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 0,
    })?;
    let vertices = [[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]].map(|[x, y]| {
        PbrVertex::new([x, y, 0.], [0., 0., -1.], [1., 0., 0., -1.], [0.; 2]).unwrap()
    });
    let mesh = meshes.create(MeshData::pbr(&vertices, &[0, 1, 2, 0, 2, 3])?)?;
    let mut materials = Materials::default();
    let mut objects = Vec::new();
    for i in 0..=64 {
        let (scale, z, emission) = match i {
            0 => (1., 0.5, [1., 0., 0.]),
            64 => (8. / W as f32, 0.25, [0., 1., 0.]),
            _ => (1., 0.75, [0., 0., 1.]),
        };
        let params = graph::Material::dielectric()
            .base_color([0., 0., 0.])
            .metallic(1.)
            .emission_nits(emission)
            .with_coverage(graph::Coverage {
                double_sided: true,
                ..Default::default()
            });
        let transform = Transform::new([
            [scale, 0., 0., 1. - scale],
            [0., 1., 0., 0.],
            [0., 0., 1., z],
        ])?;
        objects.push(
            RenderObject::new(mesh, materials.create_pbr(params, &[])?).with_transform(transform),
        );
    }
    let mut cfg =
        StandardConfig::new(view.extent).with_shader_assets(PbrShaderAssets::from_directory(
            backend.shader_format(),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders"),
        ));
    cfg.technique = Technique::VisibilityBuffer;
    cfg.front_to_back = false;
    cfg.shadows = None;
    let setup = RendererSetup::new(CameraGroup::standard(view, GeometryPrograms::Standard, cfg));
    let mut plan = setup.prepare(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
    plan.reserve_readback("color", ImageDesc::rgba16_float(W as _, H as _))?;
    let mut renderer = plan.build(backend)?;
    renderer.prepare_assets(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
    let mut frame = renderer.begin_frame()?;
    let input = frame.bind_for_view(view.id, SceneInput::new(&meshes, &materials, &objects))?;
    let images = frame.draw_view(input, &view)?;
    let color = frame.graph().readback_image("color", images.color)?;
    let id = frame.compile()?.submit()?.id();
    let mut done = renderer
        .runtime()
        .wait_for_frame(id, Duration::from_secs(30))?
        .ok_or("visibility classification timeout")?;
    let mut bytes = [0; W * H * 8];
    done.readback_into(color, &mut bytes)?;
    drop(done);
    for (i, pixel) in bytes.as_chunks::<8>().0.iter().enumerate() {
        let actual = std::array::from_fn::<_, 3, _>(|c| {
            half::f16::from_le_bytes([pixel[2 * c], pixel[2 * c + 1]]).to_f32()
        });
        let expected = if i % W < 5 {
            [1., 0., 0.]
        } else {
            [0., 1., 0.]
        };
        assert_eq!(actual, expected, "pixel ({},{})", i % W, i / W);
    }
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    super::runtime::check_validation(runtime)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a real Vulkan device"]
fn vulkan_partial_tiles_with_colliding_groups() -> PipelineResult<()> {
    exercise(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a real D3D12 device"]
fn d3d12_partial_tiles_with_colliding_groups() -> PipelineResult<()> {
    exercise(RuntimeConfig::D3D12(Default::default()))
}
