use sashiko_vegetation::{
    cooked::{self, herb as catalog},
    herb::{self, HerbDesign, HerbKind, build_asset, grow},
};

#[test]
fn individual_plants_are_bounded_and_reproducible() {
    for kind in HerbKind::ALL {
        let mut d = HerbDesign::preset(kind.name()).unwrap();
        for seed in cooked::SEEDS {
            d.seed = seed;
            let plant = grow(&d).unwrap();
            assert_eq!(
                plant,
                grow(&serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap()).unwrap()
            );
            let asset = build_asset(&plant).unwrap();
            assert_eq!(asset, build_asset(&plant).unwrap());
            assert_eq!(
                asset.shadow.is_some(),
                matches!(kind, HerbKind::Fern | HerbKind::Sasa)
            );
            for m in asset.lods.iter().chain(&asset.shadow) {
                for v in &m.vertices {
                    assert!(v.position.length() < asset.radius);
                    assert!(v.uv.iter().all(|x| (0.0..1.).contains(x)));
                    cooked::decode(&cooked::encode(v, 1.)).unwrap();
                    if v.position.y() <= 0. {
                        assert_eq!(v.wind, [0.; 2]);
                    }
                }
                for i in m.indices.as_chunks::<3>().0 {
                    let [a, b, c] = i.map(|i| m.vertices[i as usize].position);
                    assert!((b - a).cross(c - a).length() > 1e-12, "{kind:?} {i:?}");
                }
            }
        }
        d.shoots = d.herb.shoot_limit();
        if kind.is_flower() {
            d.petals = if kind == HerbKind::BlueFlower { 6 } else { 18 };
        }
        for seed in 0..32 {
            d.seed = seed;
            build_asset(&grow(&d).unwrap()).unwrap();
        }
    }
}

#[test]
fn invalid_plants_do_not_enter_growth() {
    let mut d = HerbKind::Fern.design().unwrap();
    d.arch = f32::NAN;
    assert!(grow(&d).is_err());
    d.arch = 0.3;
    d.shoots = 255;
    assert!(grow(&d).is_err());
}

#[test]
fn valley_contract_covers_each_kind_and_variant() {
    let mut spec: serde_json::Value = serde_json::from_str(include_str!("../herbs.json")).unwrap();
    let radius = spec.as_object_mut().unwrap().remove("radius_m").unwrap();
    assert_eq!(
        serde_json::from_value::<[f32; 2]>(radius).unwrap(),
        catalog::RADIUS_M
    );
    let species = HerbKind::ALL.map(|kind| (kind.name(), catalog::limits(kind)));
    assert_eq!(
        spec,
        serde_json::json!({
            "version":herb::GENERATOR_VERSION,
            "seeds":cooked::SEEDS,
            "stride":cooked::STRIDE,"maps":catalog::MAPS,"species":species
        })
    );
    let mut catalog = catalog::Catalog {
        version: herb::GENERATOR_VERSION,
        prototypes: Vec::new(),
    };
    for kind in HerbKind::ALL {
        let mut d = kind.design().unwrap();
        d.patch = !kind.is_flower();
        for (variant, seed) in cooked::SEEDS.into_iter().enumerate() {
            d.seed = seed;
            let asset = build_asset(&grow(&d).unwrap()).unwrap();
            let entry = catalog::Entry::new(&asset, variant).unwrap();
            assert_eq!(entry.seed, seed);
            for (m, limit) in asset.lods.iter().zip(catalog::limits(kind)) {
                assert!(m.indices.len() <= limit * 3);
                assert!(
                    m.vertices
                        .iter()
                        .all(|v| v.position.length() <= entry.radius)
                );
            }
            if kind == HerbKind::Grass {
                assert!(asset.projection(true).half > asset.projection(false).half);
            }
            catalog.prototypes.push(entry);
        }
    }
    catalog.validate().unwrap();
    catalog.prototypes[0].sizes[0][0] = usize::MAX;
    assert!(catalog.validate().is_err());
}

#[test]
fn valley_cannot_relabel_a_different_seed_or_layout() {
    let mut d = HerbKind::Grass.design().unwrap();
    let single = build_asset(&grow(&d).unwrap()).unwrap();
    assert!(catalog::Entry::new(&single, 0).is_err());

    d.patch = true;
    d.seed = 9999;
    let patch = build_asset(&grow(&d).unwrap()).unwrap();
    assert_eq!(patch.seed(), d.seed);
    assert!(catalog::Entry::new(&patch, 0).is_err());
    assert!(catalog::Entry::new(&patch, usize::MAX).is_err());
}
