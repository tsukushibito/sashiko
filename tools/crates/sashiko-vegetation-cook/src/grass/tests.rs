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
fn each_leaf_shares_its_sheath_anchor_and_bend_inputs() {
    // The GPU distinguishes ground runners by equal source heights. It
    // samples the wind and contact field independently for every axis.
    for name in ["noshiba", "chigaya", "mixed-grass"] {
        let mut d = GrassDesign::preset(name).unwrap();
        d.stand.side = 1.;
        let g = grow(&d).unwrap();
        let mut sheath: Option<&Axis> = None;
        let mut runner_end = None;
        let mut leaves = 0;
        for a in &g.axes {
            match a.part {
                Part::Stem if a.curve[0].y() == a.curve[2].y() => {
                    assert_eq!(a.curve[0], sheath.unwrap().root);
                    runner_end = Some(a.curve[2]);
                }
                Part::Stem => {
                    assert_eq!(a.curve[0], a.root);
                    assert!(a.curve[2].y() > a.root.y());
                    if let Some(end) = runner_end.take() {
                        assert_eq!(end, a.root);
                    }
                    sheath = Some(a);
                }
                Part::Leaf => {
                    let stem = sheath.unwrap();
                    assert_eq!(a.root, stem.root);
                    assert_eq!(a.plant, stem.plant);
                    assert_eq!(a.tile / 8, stem.tile / 8);
                    assert_eq!(a.stiffness, stem.stiffness);
                    let t = (a.curve[0].y() - a.root.y()) / (stem.curve[2].y() - a.root.y());
                    assert!((0.0..=1.0).contains(&t));
                    assert!((a.curve[0] - stem.point(t)).length() < 1e-6);
                    leaves += 1;
                }
                Part::Culm | Part::Silk => {}
            }
        }
        assert!(leaves > 0 && runner_end.is_none());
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

#[test]
fn lod_derivatives_keep_population_and_reduce_draw_size() {
    let mut d = GrassDesign::preset("plumes").unwrap();
    d.stand.side = 2.;
    let sk = grow(&d).unwrap();
    let reference = tessellate(&sk, || false).unwrap();
    let build = |d: &GrassDesign, l| {
        if l < 3 {
            lod::blades(d, &sk, l, || false)
        } else {
            lod::projection::cards(d, reference.height, l)
        }
    };
    let mut last = usize::MAX;
    for l in 0..6 {
        let level = build(&d, l).unwrap();
        assert_eq!(build(&d, l).unwrap(), level);
        if l == 0 {
            assert_eq!(level.triangles(), reference.triangles);
        }
        assert!(level.triangles() < last, "level {l}");
        last = level.triangles();
        for patch in level.cells {
            let m = &patch.mesh;
            assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
            for v in &m.vertices {
                assert!(v.position.length().is_finite());
                assert!(v.uv.iter().all(|c| (0.0..=1.0).contains(c)));
            }
        }
    }
    assert_eq!(last, 2);
    let saved = build(&d, 2).unwrap();
    d.lod[1].retention = Some(0.25);
    d.lod[3].plumes = Some(0.);
    assert_eq!(grow(&d).unwrap(), sk);
    assert_eq!(build(&d, 2).unwrap(), saved);
    assert_eq!(
        serde_json::from_value::<GrassDesign>(serde_json::to_value(&d).unwrap()).unwrap(),
        d
    );
    assert!(lod::blades(&d, &sk, 2, || true).is_err());
    d.lod[3].end = Some(1.);
    assert!(d.validate().is_err());
    d.lod[3] = Default::default();
    d.lod[5].end = Some(50.);
    assert!(d.validate().is_err());
}
#[test]
fn atlas_samples_masks_and_can_remove_only_middle_plumes() {
    let mut d = GrassDesign::preset("plumes").unwrap();
    d.stand.side = 1.;
    d.plants[1].bloom = 1.;
    d.lod[3].plumes = Some(0.);
    let sk = grow(&d).unwrap();
    let tex = |tile: usize, _u: f32, _v: f32| {
        [
            [if tile == 15 { 225 } else { 88 }, 205, 30, 255],
            [128, 128, 204, 119],
            [222, 161, 156, 255],
        ]
    };
    let a = lod::projection::bake(&d, &sk, 1., tex, || false).unwrap();
    assert_eq!(a.white[0], 0.);
    assert!(a.white[1] > 0.);
    assert!(a.coverage.iter().all(|&x| x > 0. && x < 1.));
    assert!(a.maps[0].iter().any(|p| p[3] == 0));
    assert!(a.maps[2].iter().any(|p| p[1] == 161));
    assert!(lod::projection::bake(&d, &sk, 1., tex, || true).is_err());
}

#[test]
fn projected_cards_and_ground_keep_a_pressed_path_open() {
    use lod::projection::{SIDE, bake, cards};
    let mut d = GrassDesign::preset("trail").unwrap();
    d.stand.direction = 0.;
    d.stand.pressure = 1.;
    d.stand.track = 0.8;
    for l in 3..=4 {
        let layer = cards(&d, 0.9, l).unwrap();
        for v in &layer.cells[0].mesh.vertices {
            assert!(v.position.x().abs() > 0.3);
        }
    }
    let sk = grow(&d).unwrap();
    let atlas = bake(&d, &sk, 1., |_, _, _| [[40, 180, 40, 255]; 3], || false).unwrap();
    let path = atlas.maps[0][(SIDE * 3 / 4) * SIDE + SIDE * 3 / 4];
    assert_eq!(path[3], 255);
    assert!(path[0] > path[1]);
}
