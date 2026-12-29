//! Exercise the grouped indirect ABI with actual shadow receivers on both backends.
use sashiko_renderer_core::{graph::ImageDesc, runtime::RuntimeConfig};
use sashiko_renderer_pbr::{
    PipelineResult,
    material::{Materials, graph},
    mesh::{ComputeSkinProgram, JointWeights, MeshCapacity, MeshData, Meshes, ShadowPartition},
    passes::virtual_shadow::{MeshletOptions, VirtualShadowPrograms},
    pbr,
    pipeline::{CameraGroup, RendererSetup, SceneAssets, SceneInput, StandardConfig},
    scene::RenderObject,
    techniques::GeometryPrograms,
    view::{CameraView, IDENTITY, ViewId},
};
use std::{path::Path, time::Duration};

fn check(api: RuntimeConfig) -> PipelineResult<()> {
    let dedicated = render(api, false, false, false)?;
    for (shared, compact, skinned) in [
        (true, false, false),
        (true, true, false),
        (true, false, true),
        (true, true, true),
        (false, true, true),
    ] {
        let result = render(api, shared, compact, skinned)?;
        assert!(
            result == dedicated,
            "receiver depth changed visibility with shared={shared}, compact={compact}, skinned={skinned}"
        );
    }
    Ok(())
}

fn render(
    api: RuntimeConfig,
    shared: bool,
    compact: bool,
    skinned: bool,
) -> PipelineResult<Vec<u8>> {
    let view = CameraView {
        id: ViewId(0),
        extent: [64, 32],
        camera: pbr::ViewInput::new(
            IDENTITY,
            [0., 0., -1.],
            [0., 0., 1.],
            [1., 2.],
            pbr::Projection::Orthographic,
        )?,
    };
    let quad = |x0, x1, y0, y1, z| {
        [[x0, y0, z], [x0, y1, z], [x1, y1, z], [x1, y0, z]]
            .map(|p| pbr::PbrVertex::new(p, [0., 0., -1.], [1., 0., 0., -1.], [0.; 2]).unwrap())
    };
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: 3,
        retired_mesh_versions: 0,
    })?;
    let face = [0, 1, 2, 0, 2, 3];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("standard-shaders");
    let format = api.shader_format();
    // In skinned runs the bind pose is completely outside the view.
    // Camera depth, VSM requests and colour must use the same posed stream
    // and produce the same result as the rigid reference.
    let receiver = if skinned {
        let bytes = std::fs::read(
            root.join(format.asset_directory())
                .join(format!("skin.comp.{}", format.extension())),
        )?;
        let program = ComputeSkinProgram::import(format, &bytes)?;
        let weights = [JointWeights {
            joints: [0; 4],
            weights: [1., 0., 0., 0.],
        }; 4];
        MeshData::skinned_surface(&quad(3., 5., -1., 1., 0.8), &face, 1, &weights)?
            .with_compute_skin(&program)?
    } else {
        MeshData::surface(&quad(-1., 1., -1., 1., 0.8), &face)?
    };
    let receiver = meshes.create(receiver)?;
    // 32 thin strips in reverse depth order and a separate last group
    // covering the opposite half. Different page sets catch a mismatch
    // between draw order, instance counts and SV_VertexID.
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut labels = Vec::new();
    for i in 0..33 {
        vertices.extend(if i == 32 {
            quad(-0.85, -0.3, -0.45, 0.45, 0.2)
        } else {
            let y = (i as f32 - 16.) * 0.05;
            quad(0.25, 0.75, y, y + 0.05, 0.6 - 0.01 * i as f32)
        });
        indices.extend(face.map(|index| index + 4 * i));
        labels.extend([i, i]);
    }
    let whole = meshes.create(MeshData::surface(&vertices, &indices)?)?;
    let grouped = meshes.create(MeshData::surface_with_shadow_meshlets(
        &vertices,
        &indices,
        ShadowPartition::Labels(&labels),
    )?)?;
    let mut materials = Materials::default();
    let params = graph::Material::dielectric()
        .base_color([1.; 3])
        .with_coverage(graph::Coverage {
            double_sided: true,
            ..Default::default()
        });
    let matte = materials.create_pbr(params, &[])?;
    let mut objects = [receiver, whole, grouped, grouped].map(|id| RenderObject::new(id, matte));
    objects[0].casts_shadow = false;
    if skinned {
        let pose = meshes.create_pose(receiver)?;
        meshes.set_joint_transforms(
            pose,
            &[pbr::Transform::IDENTITY.with_translation([-4., 0., 0.])?],
        )?;
        objects[0].pose = Some(pose);
    }
    for caster in &mut objects[1..] {
        caster.camera_visible = false;
    }
    // A second instance should consume no extra groups. Its left quad
    // fills the gap in the middle, exposing any missing fallback draw.
    objects[3].transform =
        pbr::Transform::new([[0.25, 0., 0., 0.15], [0., 1., 0., 0.], [0., 0., 1., 0.]])?;
    let mut config = StandardConfig::new(view.extent)
        .with_shader_assets(super::procedural::load(format, &root)?);
    let settings = pbr::ShadowSettings {
        distance: 2.,
        virtual_fallback: if compact {
            pbr::VirtualFallback::Compact
        } else {
            Default::default()
        },
        ..Default::default()
    };
    config.shadow_front_to_back = true;
    config.depth_prepass = shared;
    config.shadows = pbr::DirectionalShadows::virtual_map(
        settings,
        VirtualShadowPrograms::import(
            format,
            false,
            Some(MeshletOptions {
                max_groups: 2,
                cull: true,
                sort: true,
            }),
            |name| -> PipelineResult<_> {
                Ok(std::fs::read(
                    root.join(format.asset_directory())
                        .join(format!("{name}.{}", format.extension())),
                )?)
            },
        )?,
    );
    let mut group = CameraGroup::standard(view, GeometryPrograms::Standard, config);
    // An otherwise identical second camera sees the receiver without any
    // casters. Sharing atlas storage or invalidating both views on a cut
    // would contaminate its image or discard its ownership table.
    let second = (shared && compact && !skinned).then_some(CameraView {
        id: ViewId(1),
        ..view
    });
    if let Some(other) = second {
        group.add_view(other)?;
    }
    let setup = RendererSetup::new(group);
    let mut plan = setup.prepare(SceneAssets::new(&mut meshes, &mut materials, &objects))?;
    plan.reserve_readback("lighting", ImageDesc::rgba16_float(64, 32))?;
    if second.is_some() {
        plan.reserve_readback("other lighting", ImageDesc::rgba16_float(64, 32))?;
    }
    let mut renderer = plan.build(api)?;
    let mut other_lit = None;
    let mut draw = |active: &[usize], cut: bool| -> PipelineResult<_> {
        if cut {
            renderer.camera_cut(view.id)?;
        }
        for (i, caster) in objects.iter_mut().enumerate().skip(1) {
            caster.casts_shadow = active.contains(&i);
        }
        let input = SceneInput::new(&meshes, &materials, &objects)
            .with_bounds(pbr::Bounds::new([-1., -1., 0.], [1., 1., 1.])?)
            .with_sun(pbr::Sun::from_lux(
                [0., 0., -1.],
                [1.; 3],
                std::f32::consts::PI,
            )?);
        if let Some(other) = second
            && cut
        {
            // Drop an unsubmitted frame with an incompatible sun. Neither
            // view may publish its speculative atlas or retain a CPU lease.
            let mut abandoned = renderer.begin_frame()?;
            let changed = input.with_sun(pbr::Sun::OFF);
            let bound = abandoned.bind_for_view(view.id, changed)?;
            abandoned.draw_view(bound, &view)?;
            abandoned.draw_view(bound, &other)?;
        }
        let mut frame = renderer.begin_frame()?;
        let bound = frame.bind_for_view(view.id, input)?;
        let color = frame.draw_view(bound, &view)?.color;
        let read = frame.graph().readback_image("lighting", color)?;
        let other_read = if let Some(other) = second {
            let mut other_input = input;
            other_input.objects = &objects[..1];
            let bound = frame.bind_for_view(other.id, other_input)?;
            let image = frame.draw_view(bound, &other)?.color;
            let other_output = frame
                .update::<sashiko_renderer_pbr::pipeline::StandardPipeline>(other.id)
                .unwrap();
            assert_eq!(other_output.virtual_page_reuse(), Some(other_lit.is_some()));
            Some(frame.graph().readback_image("other lighting", image)?)
        } else {
            None
        };
        let id = frame.submit()?.id();
        let mut data = vec![0; 64 * 32 * 8];
        let mut finished = renderer
            .runtime()
            .wait_for_frame(id, Duration::from_secs(30))?
            .ok_or("shadow readback timed out")?;
        finished.readback_into(read, &mut data)?;
        if let Some(other_read) = other_read {
            let mut other = vec![0; data.len()];
            finished.readback_into(other_read, &mut other)?;
            let lit = other_lit.get_or_insert_with(|| data.clone());
            assert!(
                *lit == other,
                "second camera acquired the first camera's shadows"
            );
        }
        Ok(data)
    };
    let lit = draw(&[], false)?;
    let ordinary = draw(&[1], false)?;
    let split = draw(&[2], false)?;
    let retained = draw(&[2], true)?;
    let reference = draw(&[1, 3], true)?;
    let overflow = draw(&[2, 3], false)?;
    let restored = draw(&[], true)?;
    let pixel = |rgb: &[u8], x: usize| {
        let i = (16 * 64 + x) * 8;
        half::f16::from_le_bytes([rgb[i], rgb[i + 1]]).to_f32()
    };
    for x in [14, 48] {
        assert!(
            pixel(&ordinary, x) < pixel(&lit, x) * 0.5,
            "missing shadow at {x}"
        );
    }
    assert_eq!(pixel(&ordinary, 32), pixel(&lit, 32));
    assert!(pixel(&reference, 32) < pixel(&lit, 32) * 0.5);
    assert!(split == ordinary, "meshlet page coverage changed the image");
    assert!(retained == split, "a cut changed a stationary shadow");
    assert!(overflow == reference, "missing whole-mesh fallback");
    assert!(restored == lit, "stale shadow after removing the caster");
    let mut runtime = renderer.into_runtime()?;
    meshes.release_gpu(&mut runtime)?;
    materials.clear(&mut runtime)?;
    super::runtime::check_validation(runtime)?;
    Ok(split)
}

#[cfg(feature = "vulkan")]
#[test]
#[ignore = "requires a Vulkan GPU with multiDrawIndirect"]
fn vulkan_shadow_meshlets() -> PipelineResult<()> {
    check(RuntimeConfig::Vulkan(Default::default()))
}

#[cfg(all(windows, feature = "d3d12"))]
#[test]
#[ignore = "requires a D3D12 GPU"]
fn d3d12_shadow_meshlets() -> PipelineResult<()> {
    check(RuntimeConfig::D3D12(Default::default()))
}
