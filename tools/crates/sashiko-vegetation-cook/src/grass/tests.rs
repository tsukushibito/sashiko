use super::*;
#[test]
fn botanical_references_are_repeatable_and_well_formed() {
    for (i, name) in PRESETS[..2].iter().enumerate() {
        let mut d = GrassDesign::preset(name).unwrap();
        let first = grow(&d).unwrap();
        assert_eq!(first, grow(&d).unwrap());
        d.seed += 1;
        assert_ne!(first, grow(&d).unwrap());
        let mesh = tessellate(&first, || false).unwrap();
        assert!(mesh.triangles > 4000);
        assert_eq!(mesh.count[i], 1);
        for section in mesh.sections {
            let m = &section.mesh;
            assert_eq!(m.vertices.len(), section.joint.len());
            assert!(
                section
                    .joint
                    .iter()
                    .all(|&id| usize::from(id) <= section.joints.len())
            );
            for v in &m.vertices {
                assert!((v.normal.length() - 1.).abs() < 0.001);
                assert!(v.position.length().is_finite());
                assert!(v.uv.into_iter().all(|n| (0.0..=1.).contains(&n)));
            }
            for [a, b, c] in m.indices.as_chunks::<3>().0 {
                let p = |idx: u32| m.vertices[idx as usize].position;
                assert!((p(*b) - p(*a)).cross(p(*c) - p(*a)).length() > 0.);
            }
        }
        let mut json = serde_json::to_value(&d).unwrap();
        assert_eq!(
            serde_json::from_value::<GrassDesign>(json.clone()).unwrap(),
            d
        );
        json["plants"][0]["fibre"] = "unexpected".into();
        assert!(
            serde_json::from_value::<GrassDesign>(json)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}
#[test]
fn distribution_is_stable_under_material_edits_and_tracks_clear_the_ground() {
    let mut d = GrassDesign::preset("mixed-grass").unwrap();
    let sites = distribute(&d);
    let counts = grow_sites(&d, &sites, || false).unwrap().count;
    assert!(counts.iter().all(|n| *n > 100));
    d.plants[0].pigment = 1.2;
    assert_eq!(grow(&d).unwrap().count, counts);
    d.stand.track = 1.;
    assert!(distribute(&d).len() < sites.len());
    for (name, k) in [("turf", 1), ("cogon", 0)] {
        assert_eq!(
            grow(&GrassDesign::preset(name).unwrap()).unwrap().count[k],
            0
        );
    }
    d.stand.density = f32::NAN;
    assert!(grow(&d).is_err());
}
#[test]
fn plume_attaches_and_straw_transmits_less() {
    let mut d = GrassDesign::preset("chigaya").unwrap();
    d.plants[1].bloom = 1.;
    let sk = grow(&d).unwrap();
    let spike = sk.axes.iter().position(|a| a.part == Part::Silk).unwrap();
    assert_eq!(sk.axes[spike].curve[0], sk.axes[spike - 1].curve[2]);
    let mesh = tessellate(&sk, || false).unwrap();
    let section = &mesh.sections[0];
    let head = section.joints.len() as u16;
    let weights = section
        .mesh
        .vertices
        .iter()
        .zip(&section.joint)
        .filter(|(_, j)| **j == head)
        .map(|(v, _)| v.wind[0])
        .collect::<Vec<_>>();
    assert!(weights.len() > 100);
    assert!(weights[..4].iter().all(|w| *w == 0.));
    assert!(weights[4..].iter().all(|w| *w == 1.));
    let sample = |tile| leaf::texel(&d.plants[1], tile, 0.43, 0.65, [110, 125, 67, 255]);
    assert!(sample(10)[1][3] > sample(13)[1][3]);
    assert!(tessellate(&sk, || true).is_err());
}
#[test]
fn every_default_plot_fits_in_the_editor() {
    for name in &PRESETS[2..] {
        let d = GrassDesign::preset(name).unwrap();
        let g = grow(&d).unwrap();
        let mesh = tessellate(&g, || false).unwrap();
        assert!(mesh.sections.iter().all(|s| s.joints.len() <= 127));
    }
}
