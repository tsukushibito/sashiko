use sashiko_material::*;
use sashiko_material_cook::*;

#[test]
fn visibility_tracks_the_open_side_while_ambient_stays_fixed() -> Result<()> {
    let surface = MaterialGraph::from(Material::dielectric());
    let base = surface.compile()?;
    let t = surface
        .layer(Layer::MicroVisibility {
            texture: texture("opening"),
        })
        .compile()?;
    assert_eq!(base.coverage_key(), t.coverage_key());
    let sample = |direction, aperture| {
        t.reference()
            .evaluate(
                &t.instantiate(),
                [[0.; 2]; 2],
                Directions {
                    light: [direction, 0., 0.6],
                    ..Default::default()
                },
                |_, _| [0.8, 0.5, 0., aperture],
            )
            .unwrap()
            .unwrap()
    };
    let sunny = sample(0.8, 0.45);
    let shaded = sample(-0.8, 0.45);
    assert!(sunny.direct[0] > 0. && shaded.direct[0] < sunny.direct[0] * 0.01);
    assert_eq!(sunny.ao, shaded.ao);
    assert_eq!(sunny.diffuse, shaded.diffuse);
    assert_eq!(sample(0.8, 0.).direct, [0.; 3]);
    let clear = sample(-0.8, 1.);
    assert_eq!(clear.ao, 1.);
    assert_eq!(clear.direct, sample(0.8, 1.).direct);
    Ok(())
}

#[test]
fn material_key_follows_ports_and_coverage_has_its_own_key() -> Result<()> {
    let a = Material::dielectric().base_color(texture("stone"));
    let b = Material::metal().roughness(0.4);
    let a_then_b = MaterialGraph::from(a.clone())
        .mix(b.clone(), 0.1)
        .compile()?;
    let mut graph = MaterialGraph::from(b);
    let other = graph.push(a.clone());
    graph.output = graph.push(Node::Mix {
        a: other,
        b: SurfaceId(0),
        weight: 0.1.into(),
    });
    let b_then_a = graph.compile()?;
    assert_eq!(a_then_b.shader_key(), b_then_a.shader_key());
    assert_eq!(a_then_b.defaults(), b_then_a.defaults());
    let single = MaterialGraph::from(a).compile()?;
    assert_ne!(single.shader_key(), a_then_b.shader_key());
    assert_eq!(single.coverage_key(), a_then_b.coverage_key());
    graph.coverage.mode = AlphaMode::Mask;
    assert_ne!(single.coverage_key(), graph.compile()?.coverage_key());
    Ok(())
}

#[test]
fn overlapping_parameter_constraints_and_dead_inputs() -> Result<()> {
    let x = Scalar::parameter("same", Scope::Frame, 1.);
    let m = Material::dielectric().ior(x.clone()).roughness(x);
    let t = MaterialGraph::from(m).compile()?;
    let mut i = t.instantiate();
    assert_eq!(t.parameters().len(), 1);
    assert!(i.set(Scope::Frame, "same", &[1.1]).is_err());
    assert!(i.set(Scope::Frame, "same", &[0.9]).is_err());
    assert!(i.set(Scope::Frame, "same", &[f32::NAN]).is_err());
    i.set(Scope::Frame, "same", &[1.])?;
    let m = Material {
        detail_weight: Scalar::fixed(0.),
        detail_normal: Some(texture("pores").into()),
        detail_color: Some(texture("detail").into()),
        ao_strength: Scalar::fixed(0.),
        ao: texture("occlusion").channel(Channel::R),
        specular_color: texture("tint").into(),
        metallic: Scalar::fixed(1.),
        ..Material::default()
    };
    let t = MaterialGraph::from(m).compile()?;
    assert!(t.maps().is_empty());
    assert!(
        t.reference()
            .evaluate(
                &i,
                [[0.; 2]; 2],
                Directions::default(),
                |_, _| unreachable!()
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn ao_only_changes_indirect_and_coat_has_its_own_normal() -> Result<()> {
    let m = Material {
        ao: texture("ao").channel(Channel::R),
        ao_strength: 0.75.into(),
        emission_nits: [1., 2., 3.].into(),
        ..Material::default()
    };
    let g = m.coat(Coat {
        normal: Some(texture("coat").into()),
        roughness: 0.25.into(),
        ..Coat::default()
    });
    let t = g.compile()?;
    let i = t.instantiate();
    let mut r = t.reference();
    let mut run = |ao, normal| {
        r.evaluate(&i, [[0.; 2]; 2], Directions::default(), |m, _| {
            if m.texture.image == "ao" {
                [ao; 4]
            } else {
                normal
            }
        })
        .unwrap()
        .unwrap()
    };
    let flat = [0.5, 0.5, 1., 1.];
    let light = run(1., flat);
    let dark = run(0., flat);
    assert_eq!(dark.ao, 0.25);
    assert_eq!(dark.direct, light.direct);
    assert_eq!(dark.emission_nits, light.emission_nits);
    assert!((dark.emission_nits[0] - 0.96).abs() < 1e-6);
    assert!(run(0., [1., 0.5, 1., 1.]).direct[0] < dark.direct[0]);
    Ok(())
}

#[test]
fn reflection_is_reciprocal_and_layer_energy_is_bounded() -> Result<()> {
    use std::f32::consts::TAU;
    for model in [
        DiffuseModel::Lambert,
        DiffuseModel::Burley2012,
        DiffuseModel::Chan2018,
        DiffuseModel::Eon,
    ] {
        let substrate = Material {
            diffuse_model: model,
            roughness: 0.6.into(),
            ..Material::default()
        };
        let base = MaterialGraph::from(substrate);
        let coated = base.clone().layer(Layer::Coat(Coat::new().roughness(0.45)));
        let fabric = base.clone().layer(Layer::Sheen(Sheen::default()));
        for graph in [base, coated, fabric] {
            let template = graph.compile()?;
            let i = template.instantiate();
            let mut r = template.reference();
            let mut evaluate = |view, light| {
                r.evaluate(
                    &i,
                    [[0.; 2]; 2],
                    Directions { view, light },
                    |_, _| unreachable!(),
                )
                .unwrap()
                .unwrap()
                .direct[0]
            };
            let normal = [0., 0., 1.];
            let side = [0.8, 0., 0.6];
            assert!((evaluate(side, normal) - evaluate(normal, side) / 0.6).abs() < 0.00001);
            // Midpoint quadrature on the hemisphere at normal incidence.
            let n = 1024;
            let mut sum = 0.;
            for k in 0..n {
                let mu = (k as f32 + 0.5) / n as f32;
                sum += evaluate(normal, [(1. - mu * mu).sqrt(), 0., mu]);
            }
            let energy = sum * TAU / n as f32;
            assert!((0.6..=1.03).contains(&energy), "{model:?}: {energy}");
        }
    }
    Ok(())
}

#[test]
fn normals_use_the_inverse_uv_orientation_and_share_one_active_frame() -> Result<()> {
    let mut tile = texture("tile");
    tile.uv.rotation = std::f32::consts::FRAC_PI_2;
    tile.uv.scale = [-3., 2.];
    let mat = Material::dielectric().normal(tile.clone());
    let flat = [0.5, 0.5, 1., 1.];
    let read = |m: Material, texel| -> Result<Rgb> {
        let t = MaterialGraph::from(m).compile()?;
        Ok(t.reference()
            .evaluate(
                &t.instantiate(),
                [[0.; 2]; 2],
                Directions::default(),
                |binding, _| {
                    if binding.texture.image == "tile" {
                        texel
                    } else {
                        flat
                    }
                },
            )?
            .unwrap()
            .normal)
    };
    let near = |v: Rgb, w: Rgb| {
        assert!(
            v.into_iter().zip(w).all(|(a, b)| (a - b).abs() < 1e-5),
            "{v:?} != {w:?}"
        )
    };
    near(read(mat.clone(), [1., 0.5, 0.5, 1.])?, [0., -1., 0.]);
    near(read(mat.clone(), [0.5, 1., 0.5, 1.])?, [-1., 0., 0.]);
    let mut detail = Material::dielectric().normal(texture("base"));
    detail.detail_normal = Some(tile.clone().into());
    near(read(detail.clone(), [1., 0.5, 0.5, 1.])?, [0., -1., 0.]);

    tile.uv.set = 1;
    detail.detail_normal = Some(tile.clone().into());
    assert!(MaterialGraph::from(detail.clone()).compile().is_err());
    detail.detail_weight = Scalar::fixed(0.);
    assert_eq!(
        MaterialGraph::from(detail).compile()?.normal_uv_set(),
        Some(0)
    );
    let layer = Coat {
        normal: Some(tile.clone().into()),
        ..Default::default()
    };
    assert!(mat.coat(layer.clone()).compile().is_err());
    let mut base = Material::dielectric().base_color(texture("uv0"));
    base.normal = Some(tile.into());
    assert_eq!(base.coat(layer).compile()?.normal_uv_set(), Some(1));
    Ok(())
}
