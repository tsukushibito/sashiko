use sashiko_material::*;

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
