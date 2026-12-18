use sashiko_material::*;

fn eval(template: &MaterialTemplate) -> Response {
    template
        .reference()
        .evaluate(
            &template.instantiate(),
            [[0.; 2]; 2],
            Directions::default(),
            |_, _| [1.; 4],
        )
        .unwrap()
        .unwrap()
}

#[test]
fn graph_round_trip_and_shared_packed_map() -> Result<()> {
    let mut orm = texture("metal/roughness");
    orm.uv.set = 1;
    orm.uv.offset = [0.25, -0.125];
    let iron = Material {
        ao: orm.clone().channel(Channel::R),
        roughness: orm.clone().channel(Channel::G),
        metallic: orm.channel(Channel::B),
        ..Material::default()
    };
    let mat = iron.coat(Coat::new().weight(Scalar::parameter("wet", Scope::Instance, 0.)));
    let copy = MaterialGraph::from_json(&mat.to_json()?)?;
    assert_eq!(copy, mat);
    let t = copy.compile()?;
    assert_eq!(t.maps().len(), 1);
    assert!(t.uses_uv1());
    assert_eq!(t.operations().len(), 2);
    let mut instance = t.instantiate();
    let key = t.shader_key();
    let mut reference = t.reference();
    let mut hits = 0;
    let dry = reference
        .evaluate(
            &instance,
            [[0.25, 0.1], [0.5, 0.25]],
            Directions::default(),
            |map, uv| {
                hits += 1;
                assert_eq!(uv, [0.75, 0.125]);
                assert_eq!(map.kind, SampleKind::Linear);
                [0.3, 0.75, 0., 1.]
            },
        )?
        .unwrap();
    assert_eq!(hits, 1);
    assert_eq!(dry.roughness, 0.75);
    assert!((dry.ao - 0.3).abs() < 1e-6);
    assert!((dry.f0[0] - 0.04).abs() < 1e-6);
    let before = instance.values().to_vec();
    assert!(instance.set(Scope::Instance, "wet", &[2.]).is_err());
    assert!(instance.set(Scope::Frame, "wet", &[0.]).is_err());
    assert_eq!(instance.values(), before);
    instance.set(Scope::Instance, "wet", &[0.5])?;
    let wet = reference
        .evaluate(&instance, [[0.; 2]; 2], Directions::default(), |_, _| {
            [0.3, 0.75, 0., 1.]
        })?
        .unwrap();
    assert!(wet.f0[0] > dry.f0[0]);
    assert_eq!(instance.template().shader_key(), key);
    Ok(())
}

#[test]
fn prune_dead_layers_collapse_identical_branches_and_share_code() -> Result<()> {
    let dead = Material::metal().base_color(texture("unused"));
    let input = |name: &str, r: f32| {
        Material::dielectric()
            .base_color(texture(name))
            .roughness(r)
    };
    let mut g = input("wood", 0.3)
        .coat(Coat::new().weight(Scalar::fixed(0.)))
        .mix(dead, Scalar::fixed(0.));
    g.output = g.push(Node::Mix {
        a: g.output,
        b: SurfaceId(0),
        weight: texture("another").channel(Channel::R),
    });
    let a = g.compile()?;
    let b = MaterialGraph::from(input("rock", 0.8)).compile()?;
    assert_eq!(a.operations().len(), 1);
    assert_eq!(a.maps().len(), 1);
    assert_eq!(a.shader_key(), b.shader_key());
    assert_ne!(a.defaults(), b.defaults());
    Ok(())
}

#[test]
fn reject_invalid_edges_values_and_blends_before_sampling() {
    for data in [
        r#"{"version":1,"output":0,"nodes":[{"op":"mix","a":0,"b":0,"weight":0.4}]}"#,
        r#"{"version":1,"output":0,"nodes":[{"op":"surface","material":{"ior":0.6}}]}"#,
        r#"{"version":1,"output":0,"nodes":[{"op":"surface","material":{"base_color":0.5}}]}"#,
        r#"{"version":1,"output":0,"nodes":[{"op":"surface","material":{"roughness": {"fixed":1,"oops":2}}}]}"#,
        r#"{"version":2,"output":0,"nodes":[{"op":"surface","material":{}}]}"#,
    ] {
        assert!(MaterialGraph::from_json(data.as_bytes()).is_err(), "{data}");
    }
    let mut g = Material::metal().sheen(Sheen::default());
    g.output = g.push(Node::Blend {
        a: g.output,
        b: SurfaceId(0),
        weight: 0.5.into(),
    });
    assert!(g.compile().is_err());
    let nan = Material::metal().roughness(f32::NAN);
    assert!(MaterialGraph::from(nan).to_json().is_err());
    let mut invalid = texture("a");
    invalid.uv.set = 3;
    assert!(
        MaterialGraph::from(Material::metal().base_color(invalid))
            .compile()
            .is_err()
    );
}

#[test]
fn single_alpha_sample_can_reject_before_surface() -> Result<()> {
    let a = texture("rgba");
    let mut g = MaterialGraph::from(
        Material::metal()
            .base_color(a.clone())
            .normal(texture("normal")),
    );
    g.coverage = Coverage {
        mode: AlphaMode::Mask,
        opacity: a.channel(Channel::A),
        ..Coverage::default()
    };
    let t = g.compile()?;
    assert_eq!(t.coverage().maps, 1);
    assert_eq!(t.maps().len(), 2);
    let s = t.reference().evaluate(
        &t.instantiate(),
        [[0.; 2]; 2],
        Directions::default(),
        |m, _| {
            assert_eq!(m.texture.image, "rgba");
            [0.1; 4]
        },
    )?;
    assert!(s.is_none());
    let mut scratch = ProjectionScratch::default();
    let mut calls = 0;
    for alpha in [0.25, 0.5, 0.75] {
        let visible = scratch.covered(&t.instantiate(), [[0.; 2]; 2], |i, map, _| {
            calls += 1;
            assert_eq!(i, 0);
            assert_eq!(map.texture.image, "rgba");
            [alpha; 4]
        })?;
        assert_eq!(visible, alpha >= g.coverage.cutoff);
    }
    assert_eq!(calls, 3);
    g.coverage.mode = AlphaMode::Opaque;
    assert!(scratch.covered(
        &g.compile()?.instantiate(),
        [[0.; 2]; 2],
        |_, _, _| unreachable!()
    )?);
    Ok(())
}

#[test]
fn optical_mixing_preserves_two_distinct_lobes() -> Result<()> {
    let a = Material::metal().roughness(0.2);
    let b = Material::metal().roughness(0.6);
    let mut g = MaterialGraph::from(a.clone()).mix(b.clone(), 0.5);
    let mixed = eval(&g.compile()?);
    let expected = (eval(&MaterialGraph::from(a).compile()?).direct[0]
        + eval(&MaterialGraph::from(b).compile()?).direct[0])
        * 0.5;
    assert!((mixed.direct[0] - expected).abs() < 1e-4);
    g.output = g.push(Node::Blend {
        a: SurfaceId(0),
        b: SurfaceId(1),
        weight: 0.5.into(),
    });
    assert!(eval(&g.compile()?).direct[0] < expected);
    let water = eval(&MaterialGraph::from(Material::dielectric().ior(1.33)).compile()?);
    assert!((water.f0[0] - 0.02006).abs() < 1e-4);
    Ok(())
}
