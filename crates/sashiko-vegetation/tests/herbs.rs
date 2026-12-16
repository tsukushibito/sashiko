use sashiko_vegetation::{herb::catalog, *};

#[test]
fn shared_catalog_and_levels_are_bounded_and_reproducible() {
    let mut catalog = catalog::Catalog {
        version: catalog::VERSION,
        prototypes: Vec::new(),
    };
    for kind in HerbKind::ALL {
        let mut d = HerbDesign::preset(kind.name()).unwrap();
        for variant in 0..catalog::VARIANTS {
            d.seed = catalog::SEED + variant as u64;
            let plant = grow_herb(&d).unwrap();
            assert_eq!(
                plant,
                grow_herb(&serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap())
                    .unwrap()
            );
            let asset = build_herb_asset(&plant).unwrap();
            assert_eq!(asset, build_herb_asset(&plant).unwrap());
            catalog
                .prototypes
                .push(catalog::Entry::new(&asset, variant));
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
            build_herb_asset(&grow_herb(&d).unwrap()).unwrap();
        }
    }
    catalog.validate().unwrap();
    catalog.prototypes[0].sizes[0][0] = usize::MAX;
    assert!(catalog.validate().is_err());
}

#[test]
fn invalid_plants_do_not_enter_growth() {
    let mut d = HerbKind::Fern.design().unwrap();
    d.arch = f32::NAN;
    assert!(grow_herb(&d).is_err());
    d.arch = 0.3;
    d.shoots = 255;
    assert!(grow_herb(&d).is_err());
}

#[test]
fn valley_contract_covers_the_grouped_grass_asset() {
    let spec: serde_json::Value = serde_json::from_str(include_str!("../herbs.json")).unwrap();
    let species = HerbKind::ALL.map(|kind| (kind.name(), catalog::limits(kind)));
    assert_eq!(
        spec,
        serde_json::json!({
            "version":catalog::VERSION,
            "seeds":(0..catalog::VARIANTS).map(|i|catalog::SEED+i as u64).collect::<Vec<_>>(),
            "stride":cooked::STRIDE,"maps":catalog::MAPS,"species":species
        })
    );
    let mut d = HerbKind::Grass.design().unwrap();
    d.patch = true;
    for i in 0..catalog::VARIANTS {
        d.seed = catalog::SEED + i as u64;
        let asset = build_herb_asset(&grow_herb(&d).unwrap()).unwrap();
        for (m, limit) in asset.lods.iter().zip(catalog::limits(d.herb)) {
            assert!(m.indices.len() <= limit * 3);
            assert!(
                m.vertices
                    .iter()
                    .all(|v| v.position.length() <= asset.radius)
            );
        }
        assert!(asset.projection(true).half > asset.projection(false).half);
    }
}
