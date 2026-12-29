use sashiko_renderer_core::{graph::SampleCount, program::ManagedRasterProgram};
use sashiko_renderer_pbr::{
    material::{
        AlphaMode, MaterialDefinition, MaterialInstance, Materials, Parameter, UnlitParams, Value,
        graph,
    },
    pbr,
    pipeline::{StandardConfig, StandardPipeline},
    techniques::GeometryPrograms,
};

fn tinted() -> MaterialDefinition {
    MaterialDefinition::new(
        ManagedRasterProgram::mesh_hdr(),
        Some(ManagedRasterProgram::depth_only()),
        AlphaMode::Opaque,
        vec![Parameter::Constant {
            name: "color".into(),
            word: 16,
            default: Value::Color([1.; 4]),
        }],
    )
    .unwrap()
}
#[test]
fn revisions_are_shared_until_edited_and_survive_removal() {
    let mut materials = Materials::default();
    let handle = materials.create_unlit(Default::default()).unwrap();
    let copy = materials.duplicate(handle).unwrap();
    let first = materials.snapshot(handle).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &materials.snapshot(copy).unwrap()
    ));
    materials
        .update_unlit(handle, UnlitParams { color: [0.; 4] })
        .unwrap();
    assert!(matches!(materials.get(handle),Ok(MaterialInstance::Unlit(p)) if p.color==[0.;4]));
    assert!(
        materials
            .update_unlit(
                handle,
                UnlitParams {
                    color: [f32::NAN; 4]
                }
            )
            .is_err()
    );
    materials.remove(handle).unwrap();
    assert!(materials.get(handle).is_err());
    assert!(matches!(&*first,MaterialInstance::Unlit(p) if p.color==[1.;4]));
    assert!(Materials::default().get(copy).is_err());
    let pbr = materials
        .create_pbr(graph::Material::dielectric(), &[])
        .unwrap();
    assert_eq!(materials.get(pbr).unwrap().alpha_mode(), AlphaMode::Opaque);
}
#[test]
fn overrides_are_typed_and_updates_are_atomic() {
    let def = tinted();
    let mut materials = Materials::default();
    let handle = materials.create_custom(&def, &[]).unwrap();
    let value = |m: &Materials| match m.get(handle).unwrap() {
        MaterialInstance::Custom(c) => match c.value("color") {
            Some(Value::Color(v)) => *v,
            _ => panic!(),
        },
        _ => panic!(),
    };
    assert_eq!(value(&materials), [1.; 4]);
    assert!(
        materials
            .update_custom(
                handle,
                &[
                    ("color", Value::Color([0.; 4])),
                    ("missing", Value::Float(1.))
                ]
            )
            .is_err()
    );
    assert!(
        materials
            .update_custom(handle, &[("color", Value::Float(0.))])
            .is_err()
    );
    assert_eq!(value(&materials), [1.; 4]);
    materials
        .update_custom(handle, &[("color", Value::Color([0.; 4]))])
        .unwrap();
    assert_eq!(value(&materials), [0.; 4]);
}

#[test]
fn standard_shadow_setup_reports_unsupported_virtual_casters()
-> sashiko_renderer_pbr::PipelineResult<()> {
    use sashiko_renderer_pbr::{
        mesh::{MeshCapacity, MeshData, Meshes, unlit::Vertex},
        pbr::{Projection, ViewInput},
        pipeline::*,
        scene::RenderObject,
        techniques::GeometryPrograms,
        view::{CameraView, IDENTITY, ViewId},
    };
    let camera = CameraView {
        id: ViewId(0),
        extent: [16; 2],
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
    let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]].map(|position| Vertex {
        position,
        color: [1.; 4],
    });
    let mesh = meshes.create(MeshData::unlit(&vertices, &[0, 1, 2])?)?;
    let mut materials = Materials::default();
    for material in [
        materials.create_unlit(Default::default())?,
        materials.create_custom(&tinted(), &[])?,
    ] {
        for (virtual_shadows, casts_shadow) in [(true, true), (true, false), (false, true)] {
            let mut config = StandardConfig::new(camera.extent);
            config.shadows =
                if virtual_shadows {
                    pbr::DirectionalShadows::virtual_map(Default::default(),
                    sashiko_renderer_pbr::passes::virtual_shadow::VirtualShadowPrograms::metadata())
                } else {
                    pbr::DirectionalShadows::Cascades(Default::default())
                };
            let setup = RendererSetup::new(CameraGroup::standard(
                camera,
                GeometryPrograms::Standard,
                config,
            ));
            let mut object = RenderObject::new(mesh, material);
            object.casts_shadow = casts_shadow;
            let objects = [object];
            let assets = SceneAssets::new(&mut meshes, &mut materials, &objects);
            if virtual_shadows && casts_shadow {
                let error = setup
                    .prepare(assets)
                    .err()
                    .expect("unsupported caster accepted");
                assert!(
                    error
                        .to_string()
                        .contains("virtual sun shadows require PBR casters")
                );
            } else {
                setup.prepare(assets)?;
            }
        }
    }
    Ok(())
}
#[test]
fn rejects_incompatible_abis_and_scene_modes_at_preparation() {
    assert!(
        MaterialDefinition::new(
            ManagedRasterProgram::mesh(),
            None,
            AlphaMode::Opaque,
            vec![]
        )
        .is_err()
    );
    assert!(
        MaterialDefinition::new(
            ManagedRasterProgram::mesh_hdr(),
            None,
            AlphaMode::Opaque,
            vec![Parameter::Constant {
                name: "overlap".into(),
                word: 14,
                default: Value::Color([0.; 4])
            }]
        )
        .is_err()
    );
    let config = StandardConfig {
        technique: Default::default(),
        shader_assets: Default::default(),
        depth_prepass: false,
        two_pass_occlusion: false,
        batch_instances: false,
        front_to_back: false,
        shadow_front_to_back: false,
        fxaa: false,
        display: None,
        extent: [16; 2],
        clear_color: [0.; 4],
        shadows: Default::default(),
        samples: SampleCount::X4,
    };
    let limits = pbr::SceneLimits {
        max_indirect_shadow_capsules: 0,
        max_lightmapped_draws: 0,
        max_character_draws: 0,
        frames_in_flight: std::num::NonZeroUsize::MIN,
        max_draws: 1,
        max_visibility_groups: None,
        max_materials: 1,
        max_transforms: 0,
        max_shadowed_rect_lights: 0,
        max_local_lights: 0,
        max_shadow_casters: 0,
    };
    assert!(
        StandardPipeline::new(GeometryPrograms::Standard, config, limits, &[tinted()]).is_err()
    );
}

#[test]
fn native_character_programs_follow_scene_capacity_and_lighting() {
    use sashiko_renderer_pbr::{
        passes::{pbr::PbrShaderAssets, virtual_shadow::VirtualShadowPrograms},
        shader_assets::ShaderFormat,
        techniques::Technique,
    };
    let limits = pbr::SceneLimits {
        max_indirect_shadow_capsules: 0,
        max_lightmapped_draws: 0,
        max_character_draws: 2,
        frames_in_flight: std::num::NonZeroUsize::MIN,
        max_draws: 2,
        max_visibility_groups: None,
        max_materials: 2,
        max_transforms: 2,
        max_shadowed_rect_lights: 0,
        max_local_lights: 0,
        max_shadow_casters: 2,
    };
    let config = StandardConfig::new([64; 2]);
    for technique in [Technique::ForwardPlus, Technique::VisibilityBuffer] {
        for lights in [false, true] {
            let programs = GeometryPrograms::metadata(technique, lights);
            let limits = pbr::SceneLimits {
                max_local_lights: usize::from(lights),
                ..limits
            };
            let standard = StandardPipeline::new(
                programs.clone(),
                config.clone(),
                pbr::SceneLimits {
                    max_character_draws: 0,
                    ..limits
                },
                &[],
            )
            .unwrap();
            assert!(
                !PbrShaderAssets::default()
                    .raster_modules(standard.preparation())
                    .iter()
                    .any(|s| s.starts_with("character"))
            );
            let actors = StandardPipeline::new(programs, config.clone(), limits, &[]).unwrap();
            let modules = PbrShaderAssets::default().raster_modules(actors.preparation());
            assert!(modules.contains("character_small.vert"));
            assert!(modules.contains(if lights {
                "character_forward_plus.frag"
            } else {
                "character.frag"
            }));
        }
    }
    let mut msaa = config.clone();
    msaa.samples = SampleCount::X4;
    let mut virtual_sun = config.clone();
    virtual_sun.shadows =
        pbr::DirectionalShadows::virtual_map(Default::default(), VirtualShadowPrograms::metadata());
    let unsupported = config.with_shader_assets(PbrShaderAssets::new(ShaderFormat::Wgsl, |_| {
        panic!("must reject before loading any character stage")
    }));
    for unsupported in [msaa, virtual_sun, unsupported] {
        let error = StandardPipeline::new(GeometryPrograms::Standard, unsupported, limits, &[])
            .err()
            .expect("unsupported configuration accepted");
        assert!(error.to_string().contains("character"), "{error}");
    }
}

#[test]
fn texture_slots_can_be_declared_before_gpu_upload() {
    let slot = |name: &str, group, binding, default| Parameter::Binding {
        name: name.into(),
        group,
        binding,
        default,
    };
    let def = MaterialDefinition::new(
        ManagedRasterProgram::textured_mesh_hdr(),
        None,
        AlphaMode::Opaque,
        vec![
            slot("offset", 0, 0, None),
            slot("map", 1, 0, None),
            slot(
                "sampler",
                1,
                1,
                Some(Value::Sampler(
                    sashiko_renderer_core::program::SamplerDescriptor::LinearRepeat,
                )),
            ),
        ],
    )
    .unwrap();
    let mut materials = Materials::default();
    assert!(materials.create_custom(&def, &[]).is_err());
    assert!(
        materials
            .create_custom(
                &def,
                &[("offset", Value::Float(2.)), ("map", Value::Color([1.; 4]))]
            )
            .is_err()
    );
}

#[test]
fn application_slots_survive_style_changes_but_never_reuse_a_material_revision() {
    use sashiko_renderer::{instance::MaterialTable, pipeline::MaterialBindings};
    use sashiko_renderer_pbr::material::PbrMaterial;
    let mut palette = MaterialTable::default();
    let slot = palette.insert([1., 0.5, 0.25]);
    let mut standard = Materials::default();
    let mut alternate = Materials::default();
    let material = || PbrMaterial::bind(graph::Material::dielectric(), &[]).unwrap();
    standard.insert_pbr_at(slot, material()).unwrap();
    let version = standard.revision(slot).unwrap();
    let stored = standard.snapshot(slot).unwrap();
    assert!(
        standard
            .create_unlit_at(slot, UnlitParams::default())
            .is_err()
    );
    assert!(standard.insert_pbr_at(slot, material()).is_err());
    assert!(std::sync::Arc::ptr_eq(
        &stored,
        &standard.snapshot(slot).unwrap()
    ));
    assert_eq!(standard.revision(slot).unwrap(), version);
    alternate
        .create_unlit_at(slot, UnlitParams::default())
        .unwrap();
    assert_ne!(alternate.revision(slot).unwrap(), version);
    standard.remove(slot).unwrap();
    standard.insert_pbr_at(slot, material()).unwrap();
    assert_ne!(standard.revision(slot).unwrap(), version);
    assert_eq!(*palette.get(slot).unwrap(), [1., 0.5, 0.25]);
}
