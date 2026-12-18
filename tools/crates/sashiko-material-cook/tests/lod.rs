use sashiko_material::*;
use sashiko_material_cook::PlanLods;

fn compile(graph: &MaterialGraph) -> MaterialLods {
    let bytes = graph.to_json().unwrap();
    let graph = MaterialGraph::from_json(&bytes).unwrap();
    let plan = graph.plan_lods().unwrap();
    let encoded = serde_json::to_vec(&plan).unwrap();
    let decoded: LodPlan = serde_json::from_slice(&encoded).unwrap();
    decoded.compile().unwrap()
}

#[test]
fn fit_agreeing_lobes_but_retain_sharp_clearcoat_and_dynamic_parameters() {
    let m = Material::dielectric()
        .base_color([0.6, 0.3, 0.1])
        .roughness(0.6);
    let graph = MaterialGraph::from(m.clone()).mix(m.clone().base_color([0.3, 0.2, 0.1]), 0.35);
    let lods = compile(&graph);
    assert_eq!(lods.report().decision, LodDecision::Automatic);
    assert_eq!(lods.report().full.operations, 3);
    assert_eq!(lods.report().candidate.unwrap().operations, 1);
    assert!(lods.report().error.unwrap().max < 0.001);
    assert_eq!(
        lods.distant().unwrap().coverage_key(),
        lods.full().coverage_key()
    );

    let sharp = m.clone().coat(Coat::new().weight(0.9).roughness(0.1));
    let lods = compile(&sharp);
    assert_eq!(lods.report().decision, LodDecision::ErrorLimit);
    assert!(!lods.report().error.unwrap().within_budget());
    assert!(lods.distant().is_none());
    let wet = m.coat(Coat::new().weight(Scalar::parameter("rain", Scope::Frame, 0.)));
    let lods = compile(&wet);
    assert_eq!(lods.report().decision, LodDecision::Mutable);
    assert!(lods.distant().is_none());
    let lods = compile(&graph.with_lod(LodPolicy::Disabled));
    assert_eq!(lods.report().decision, LodDecision::Disabled);
    assert_eq!(lods.templates().count(), 1);
}

#[test]
fn alpha_and_emission_are_exact_and_texture_evidence_is_required() {
    let leaf = texture("leaf");
    let mut detail = texture("normal");
    detail.uv.set = 1;
    detail.uv.scale = [3., 2.];
    let mut m = Material::dielectric()
        .base_color(leaf.clone())
        .roughness(0.8);
    m.detail_normal = Some(detail.into());
    m.emission_nits = texture("glow").into();
    let mut g = MaterialGraph::from(m);
    g.coverage.mode = AlphaMode::Mask;
    g.coverage.double_sided = true;
    g.coverage.opacity = leaf.channel(Channel::A);
    assert_eq!(compile(&g).report().decision, LodDecision::MissingSamples);
    let mut calls = 0;
    let lods = g
        .clone()
        .plan_lods_with(|_, binding, uv| {
            calls += 1;
            match binding.texture.image.as_str() {
                "leaf" => Some([0.1, 0.6, 0.1, if uv[0] < 0.5 { 0. } else { 1. }]),
                "normal" => Some([0.5 + 0.001 * (uv[0] - 1.5), 0.5, 1., 1.]),
                "glow" => Some([0.3, 0.2, 0.1, 1.]),
                _ => panic!(),
            }
        })
        .unwrap()
        .compile()
        .unwrap();
    assert_eq!(calls, 64 * 3);
    let report = lods.report();
    assert_eq!(report.decision, LodDecision::Automatic, "{report:?}");
    assert_eq!(report.error.unwrap().observations, 32 * 28);
    assert_eq!(lods.distant_maps(), &[0, 2]);
    let far = lods.distant().unwrap();
    assert!(!far.uses_uv1());
    assert!(far.requires_uv1_layout());
    assert!(lods.full().requires_uv1_layout());
    assert_eq!(far.coverage_key(), lods.full().coverage_key());
    let [Operation::Surface(s)] = far.operations() else {
        panic!()
    };
    let ValueRef::Uniform(i) = s.roughness.factor else {
        panic!()
    };
    assert!(far.defaults()[i] > 0.8);
    let missing = g
        .clone()
        .plan_lods_with(|_, _, _| Some([f32::NAN; 4]))
        .unwrap();
    assert_eq!(missing.report().decision, LodDecision::MissingSamples);
    let masked = g.clone().plan_lods_with(|_, _, _| Some([0.; 4])).unwrap();
    assert_eq!(masked.report().decision, LodDecision::NoCoverage);
    let strong = g
        .plan_lods_with(|_, _, _| Some([0.95, 0.7, 1., 1.]))
        .unwrap();
    assert_eq!(strong.report().decision, LodDecision::ErrorLimit);
}

#[test]
fn manual_is_explicit_but_never_changes_coverage_emission_or_binding_contract() {
    let simple = Material::metal().roughness(0.5);
    let rich = simple.clone().coat(Coat::new());
    let graph = rich.clone().with_lod(LodPolicy::manual(simple.clone()));
    let lods = compile(&graph);
    assert_eq!(lods.report().decision, LodDecision::Manual);
    assert!(lods.report().error.is_none());
    assert!(lods.distant().is_some());
    let invalid = |d| {
        assert!(
            rich.clone()
                .with_lod(LodPolicy::manual(d))
                .plan_lods()
                .is_err()
        )
    };
    let mut far = MaterialGraph::from(simple.clone());
    far.coverage.mode = AlphaMode::Mask;
    invalid(far);
    invalid(graph);
    invalid(simple.clone().base_color(texture("new")).into());
    invalid(
        simple
            .clone()
            .roughness(Scalar::parameter("r", Scope::Material, 0.7))
            .into(),
    );
    let mut light = simple.clone();
    light.emission_nits = [1.; 3].into();
    invalid(light.clone().into());
    assert!(
        light
            .clone()
            .coat(Coat::new())
            .with_lod(LodPolicy::manual(light))
            .plan_lods()
            .is_err()
    );
    let mut transparent = rich;
    transparent.coverage.mode = AlphaMode::Blend;
    assert_eq!(
        compile(&transparent).report().decision,
        LodDecision::Transparent
    );
}

#[test]
fn automatic_detail_fit_does_not_resurrect_an_eliminated_map() {
    let mut material = Material::dielectric().base_color(Color::Map {
        texture: texture("unused"),
        factor: Factor::Fixed { fixed: [0.; 3] },
        channel: Channel::R,
    });
    material.detail_color = Some(texture("detail").into());
    let lods = MaterialGraph::from(material)
        .plan_lods_with(|_, binding, _| {
            assert_eq!(binding.texture.image, "detail");
            Some([1.; 4])
        })
        .unwrap()
        .compile()
        .unwrap();
    assert_eq!(lods.full().maps().len(), 1);
    assert!(lods.distant().unwrap().maps().is_empty());
}

#[test]
fn tiled_detail_must_not_alias_to_a_single_flat_texel() {
    let mut tile = texture("detail");
    tile.uv.scale = [8., 16.];
    let graph = MaterialGraph::from(Material::dielectric().normal(tile));
    let plan = graph
        .plan_lods_with(|_, _, [u, v]| {
            // At cell centers these tangents would all be flat.
            let tilted = (u.fract() - 0.5).abs() > 0.15 && v.fract() > 0.2;
            Some([if tilted { 0.95 } else { 0.5 }, 0.5, 1., 1.])
        })
        .unwrap();
    assert_eq!(plan.report().decision, LodDecision::ErrorLimit);
    assert!(plan.compile().unwrap().distant().is_none());
}

#[test]
fn normal_channel_requirements_survive_sample_sharing_and_lod() {
    let xyz = texture("n");
    let mut xy = NormalMap::from(xyz.clone());
    xy.encoding = NormalEncoding::Xy;
    let near = Material::dielectric().normal(xy.clone());
    let far = Material::dielectric().normal(xyz.clone());
    assert!(!MaterialGraph::from(near.clone()).compile().unwrap().maps()[0].needs_normal_z);
    assert!(
        MaterialGraph::from(near.clone())
            .with_lod(LodPolicy::manual(far))
            .plan_lods()
            .is_err()
    );
    let mut both = near;
    both.detail_normal = Some(xyz.into());
    let t = MaterialGraph::from(both).compile().unwrap();
    assert_eq!(t.maps().len(), 1);
    assert!(t.maps()[0].needs_normal_z);
}

#[test]
fn reject_untrusted_cook_mismatch() {
    let m = Material::dielectric().roughness(0.7);
    let g = MaterialGraph::from(m.clone()).mix(m, 0.2);
    let plan = g.plan_lods().unwrap();
    let mut json = serde_json::to_value(plan).unwrap();
    assert_eq!(json[1]["report"]["decision"], "automatic");
    for (pointer, invalid) in [
        ("/1/report/error/observations", serde_json::json!(1)),
        ("/1/report/error/p95", serde_json::json!(2.01)),
        ("/1/report/error/max", serde_json::json!(8.01)),
        ("/1/report/candidate/samples", serde_json::json!(1)),
        (
            "/1/automatic/coverage/double_sided",
            serde_json::json!(true),
        ),
    ] {
        let original = json.pointer(pointer).unwrap().clone();
        *json.pointer_mut(pointer).unwrap() = invalid;
        let plan: LodPlan = serde_json::from_value(json.clone()).unwrap();
        assert!(plan.compile().is_err(), "{pointer}");
        *json.pointer_mut(pointer).unwrap() = original;
    }
}

#[test]
fn only_the_cooker_searches_for_a_distant_graph() -> Result<()> {
    let graph = MaterialGraph::from(Material::metal()).mix(Material::metal(), 0.5);
    let procedural = LodPlan::authored(graph.clone())?.compile()?;
    assert!(procedural.distant().is_none());
    let cooked = graph.plan_lods()?;
    let encoded = serde_json::to_vec(&cooked)?;
    let restored: LodPlan = serde_json::from_slice(&encoded)?;
    let levels = restored.compile()?;
    assert_eq!(levels.report().decision, LodDecision::Automatic);
    assert!(levels.distant().is_some());
    assert_eq!(levels.full().shader_key(), procedural.full().shader_key());
    Ok(())
}
