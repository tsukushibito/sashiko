use super::*;
use crate::{
    material::{AlphaMode, MaterialInstance, MaterialReservations, Materials, graph},
    mesh::{MeshCapacity, MeshData, Meshes},
    pbr,
    pipeline::{SceneInput, ViewRenderer},
    scene::RenderObject,
    view::{CameraView, IDENTITY, ViewId},
};
use sashiko_renderer_core::{
    graph::GraphPool,
    runtime::{Runtime, RuntimeConfig, RuntimeLimits},
};
use std::{error::Error, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const WAIT: Duration = Duration::from_secs(10);

// The first instance is an alpha-tested occluder. Its siblings behind it
// share a mesh with visible instances in both halves of each 64-lane group.
// Cross the 1024-transform page boundary and leave a partially filled group.
const COUNT: usize = 1032;
fn rear_depth(i: usize) -> f32 {
    0.7 + (COUNT - 1 - i) as f32 * 0.0001
}

fn check(mut config: RuntimeConfig) -> Result<()> {
    let [w, h] = EXTENT;
    let mut shaders = PbrShaderAssets::fixture(config.shader_format())?;
    let surface = |mode, emission: [f32; 3]| {
        graph::Material::dielectric()
            .base_color([0.; 3])
            .emission_nits(emission)
            .with_coverage(graph::Coverage {
                mode,
                double_sided: true,
                ..Default::default()
            })
    };
    let front = surface(AlphaMode::Mask, [1., 0., 0.]);
    let back = surface(AlphaMode::Opaque, [0., 1., 0.]);
    shaders.register_graphs([front.clone(), back.clone()])?;
    let pipeline = StandardPipeline::new(
        GeometryPrograms::Standard,
        StandardConfig {
            shader_assets: shaders,
            two_pass_occlusion: true,
            front_to_back: false,
            ..StandardConfig::new(EXTENT)
        },
        limits(COUNT),
        &[],
    )?;
    let mut materials = Materials::default();
    let front = materials.create_pbr(front, &[])?;
    let back = materials.create_pbr(back, &[])?;
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 1,
        retired_mesh_versions: 1,
    })?;
    let corners = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[x, y]| {
        pbr::PbrVertex::new([x, y, 0.], [0., 0., -1.], [1., 0., 0., 1.], [0.; 2]).unwrap()
    });
    let mesh = meshes.create(MeshData::surface(&corners, &[0, 1, 2, 2, 3, 0])?)?;
    let quad = |material, size, x, y, z| -> Result<_> {
        Ok(RenderObject {
            transform: pbr::Transform::new([
                [size, 0., 0., x],
                [0., size, 0., y],
                [0., 0., 1., z],
            ])?,
            casts_shadow: false,
            ..RenderObject::new(mesh, material)
        })
    };
    let mut objects = vec![quad(front, 0.47, 0., -0.33, 0.25)?];
    for i in 1..COUNT {
        let (x, y) = if i % 4 == 3 { (0.7, 0.58) } else { (0., -0.33) };
        objects.push(quad(back, 0.04, x, y, rear_depth(i))?);
    }
    let mut views = ViewRenderer::new();
    let mut prep = Preparation::new(NonZeroUsize::MIN);
    let group = views.prepare_pipeline(
        pipeline,
        EXTENT,
        NonZeroUsize::new(2).unwrap(),
        None,
        &mut prep,
    )?;
    meshes.reserve(&mut prep)?;
    // This low-level two-view fixture bypasses scene setup. The two
    // immutable material revisions are shared by both views.
    let mut uniforms = MaterialReservations::default();
    for handle in [front, back] {
        let MaterialInstance::Pbr(pbr) = materials.get(handle)? else {
            unreachable!("both test materials are PBR");
        };
        uniforms.include(pbr)?;
    }
    uniforms.reserve(&mut prep, 0)?;
    config.fit_preparation(&prep, 0, 1024 * 1024)?;
    let limits = prep.runtime_limits(RuntimeLimits::default())?;
    let capacity = limits.graph;
    let mut pool = GraphPool::new(capacity, 1)?;
    let mut runtime = Runtime::new(config, limits, prep.working_set())?;
    if let Some(id) = views.initialize_pipeline(group, &mut runtime)? {
        drop(
            runtime
                .wait_for_frame(id, WAIT)?
                .ok_or("pipeline timeout")?,
        );
    }
    materials.prepare_samplers(&mut runtime, [front, back])?;
    if let Some(id) = meshes.prepare_gpu(&mut runtime, &mut GraphPool::new(capacity, 1)?)? {
        drop(runtime.wait_for_frame(id, WAIT)?.ok_or("mesh timeout")?);
    }
    if let Some(id) = materials.prepare_gpu(&mut runtime, &mut GraphPool::new(capacity, 1)?)? {
        drop(
            runtime
                .wait_for_frame(id, WAIT)?
                .ok_or("material timeout")?,
        );
    }
    let view = CameraView {
        id: ViewId(7),
        extent: EXTENT,
        camera: pbr::ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            pbr::Projection::Orthographic,
        )?,
    };
    views.register_view(group, &view)?;
    // From behind, the large quad cannot hide any of the small ones. The
    // two views share input and a graph, but never a depth history or cut.
    let mut reverse = IDENTITY;
    reverse[2][2] = -1.;
    reverse[3][2] = 1.;
    let other = CameraView {
        id: ViewId(8),
        extent: EXTENT,
        camera: pbr::ViewInput::new(
            reverse,
            [0., 0., 2.],
            [0., 0., -1.],
            [1., 2.],
            pbr::Projection::Orthographic,
        )?,
    };
    views.register_view(group, &other)?;
    views.prepare_scene(group, SceneInput::new(&meshes, &materials, &objects))?;
    for step in 0..7 {
        if step == 3 {
            objects[0] = quad(front, 0.47, -0.8, -0.33, 0.25)?;
        }
        if step == 5 {
            views.camera_cut(view.id)?;
        }
        let draws = if step == 6 { &[][..] } else { &objects[..] };
        let mut recording = views.begin_frame(&mut pool)?;
        let input = recording.bind_scene(group, SceneInput::new(&meshes, &materials, draws))?;
        recording.draw_view(input, &view)?;
        let output = recording
            .update::<crate::pipeline::StandardPipeline>(view.id)
            .unwrap();
        let images = output.scene;
        let decisions = output.occlusion_capture;
        assert_eq!(decisions.is_some(), (2..=4).contains(&step), "step {step}");
        recording.draw_view(input, &other)?;
        let opposite = recording
            .update::<crate::pipeline::StandardPipeline>(other.id)
            .unwrap()
            .occlusion_capture;
        assert_eq!(opposite.is_some(), (2..=5).contains(&step), "step {step}");
        // Neither an abandoned cold start nor an abandoned reveal can
        // publish a projection, consume a history or change its contents.
        if step == 0 || step == 3 {
            drop(recording);
            continue;
        }
        let graph = recording.graph();
        let mut read = |(buffer, n)| {
            assert_eq!(n, COUNT);
            graph.readback_buffer("visibility", buffer, 0, (COUNT * RESULT) as u64)
        };
        let flags = decisions.map(&mut read).transpose()?;
        let other_flags = opposite.map(read).transpose()?;
        let depth = graph.readback_image("depth", images.depth.unwrap())?;
        let hdr = graph.readback_image("color", images.hdr)?;
        let submission = recording.submit(&mut runtime)?;
        let mut frame = runtime
            .wait_for_frame(submission.id(), WAIT)?
            .ok_or("frame timeout")?;
        if let Some(handle) = other_flags {
            let mut bytes = vec![0; COUNT * RESULT];
            frame.readback_into(handle, &mut bytes)?;
            for (i, record) in bytes.as_chunks::<RESULT>().0.iter().enumerate() {
                assert_eq!(record[0], 1, "opposite view at step {step}, candidate {i}");
            }
        }
        if let Some(flags) = flags {
            let mut bytes = vec![0; COUNT * RESULT];
            frame.readback_into(flags, &mut bytes)?;
            for (i, record) in bytes.as_chunks::<RESULT>().0.iter().enumerate() {
                let expected = if i == 0 || i % 4 == 3 {
                    1
                } else if step == 2 {
                    0
                } else {
                    2
                };
                assert_eq!(record[0], expected, "step {step}, candidate {i}");
            }
        }
        let mut depths = vec![0; (w * h * 4) as usize];
        frame.readback_into(depth, &mut depths)?;
        let mut colors = vec![0; (w * h * 8) as usize];
        frame.readback_into(hdr, &mut colors)?;
        let pixel = |x, y, z: f32, green| {
            let i = (y * w + x) as usize;
            let actual = f32::from_le_bytes(depths[4 * i..4 * i + 4].try_into().unwrap());
            assert!(
                (actual - z).abs() < 0.00001,
                "step {step}, ({x},{y}): {actual} vs {z}"
            );
            if z < 1. {
                let channel = |k: usize| {
                    u16::from_le_bytes(colors[8 * i + k..8 * i + k + 2].try_into().unwrap())
                };
                assert_eq!(channel(2) > channel(0), green, "step {step}, ({x},{y})");
            }
        };
        if step == 6 {
            pixel(64, 31, 1., false);
        } else {
            pixel(
                64,
                31,
                if step < 3 {
                    0.25
                } else {
                    rear_depth(COUNT - 2)
                },
                step >= 3,
            );
            pixel(109, 73, rear_depth(COUNT - 1), true);
        }
    }
    views.clear(&mut runtime)?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    crate::validation::check_validation(runtime)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires real Vulkan GPU"]
fn vulkan_disocclusion() -> Result<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires real D3D12 GPU"]
fn d3d12_disocclusion() -> Result<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
