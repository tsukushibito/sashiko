use sashiko_material::*;

#[test]
fn mineral_projection_preserves_units_and_color_spaces() -> Result<()> {
    let layer = |period_m| {
        MaterialGraph::from(Material::dielectric()).layer(Layer::Mineral {
            color: "albedo".into(),
            relief: "height".into(),
            weather: "age".into(),
            film: Scalar::parameter("film", Scope::Instance, 0.),
            period_m,
        })
    };
    let g = layer(2.56);
    assert_eq!(MaterialGraph::from_json(&g.to_json()?)?, g);
    let p = g.compile()?;
    assert_eq!(p.maps().len(), 3);
    assert_eq!(p.maps()[0].kind, SampleKind::Srgb);
    assert!(p.maps()[1..].iter().all(|t| t.kind == SampleKind::Linear));
    assert_ne!(p.shader_key(), layer(1.).compile()?.shader_key());
    assert_eq!(p.coverage_key(), layer(1.).compile()?.coverage_key());
    for invalid in [0., f32::NAN, f32::INFINITY, -1., 2048.] {
        assert!(layer(invalid).compile().is_err());
    }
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
fn linear_bed_normals_only_affect_fully_paged_blends() -> Result<()> {
    let layer = |enabled| Layer::GroundCover {
        color: "color".into(),
        relief: "relief".into(),
        weights: "weights".into(),
        extra: "extra".into(),
        water: "water".into(),
        hybrid_grid: Some("weights".into()),
        compact_tint: Some("tint".into()),
        linear_bed_normals: enabled,
    };
    let base = MaterialGraph::from(Material::dielectric());
    let off = base.clone().layer(layer(false));
    let on = base.clone().layer(layer(true));
    let encoded = String::from_utf8(off.to_json()?).unwrap();
    assert!(!encoded.contains("linear_bed_normals"));
    assert_eq!(MaterialGraph::from_json(encoded.as_bytes())?, off);
    assert_eq!(off.compile()?.shader_key(), on.compile()?.shader_key());
    assert_eq!(
        off.hybrid_ground().unwrap().compile()?.shader_key(),
        on.hybrid_ground().unwrap().compile()?.shader_key()
    );
    let a = off.paged_ground().unwrap().compile()?;
    let b = on.paged_ground().unwrap().compile()?;
    assert_ne!(a.shader_key(), b.shader_key());
    assert_eq!(a.coverage_key(), b.coverage_key());
    assert_eq!(a.maps(), b.maps());

    let compact = on.compact_ground().unwrap();
    assert_eq!(MaterialGraph::from_json(&compact.to_json()?)?, compact);
    let packed = compact.compile()?;
    assert_ne!(packed.shader_key(), b.shader_key());
    assert_eq!(packed.coverage_key(), b.coverage_key());
    assert!(
        packed
            .maps()
            .iter()
            .any(|m| m.texture.image == "tint" && m.kind == SampleKind::Srgb)
    );
    assert!(packed.maps().iter().all(|m| m.texture.image != "extra"));
    let mut hybrid = on.hybrid_ground().unwrap();
    let Node::Layer {
        layer: Layer::GroundPages {
            linear_bed_normals, ..
        },
        ..
    } = &mut hybrid.nodes[hybrid.output.0]
    else {
        unreachable!()
    };
    *linear_bed_normals = true;
    let mut invalid = on.hybrid_ground().unwrap();
    let Node::Layer {
        layer: Layer::GroundPages { compact_site, .. },
        ..
    } = &mut invalid.nodes[invalid.output.0]
    else {
        unreachable!()
    };
    *compact_site = true;
    assert!(invalid.compile().is_err());
    assert!(hybrid.compile().is_err());
    let coat = Layer::Coat(Coat::new());
    assert!(
        off.compact_ground()
            .unwrap()
            .layer(coat.clone())
            .compile()
            .is_err()
    );
    assert!(
        on.paged_ground()
            .unwrap()
            .layer(coat.clone())
            .compile()
            .is_err()
    );
    assert!(
        base.clone()
            .layer(coat)
            .layer(layer(true))
            .compile()
            .is_err()
    );
    assert!(
        base.mix(Material::metal(), 0.5)
            .layer(layer(true))
            .compile()
            .is_err()
    );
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
