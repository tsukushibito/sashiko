use super::*;

#[test]
fn crest_meets_both_surfaces_smoothly_without_crossing_the_road() {
    use crate::grading::earthwork;
    for bank in [0., 0.001, 0.5, 1., 6., 40.] {
        assert_eq!(earthwork(0., bank), 0.);
        assert_eq!(earthwork(bank + 4., bank), 4.);
        for i in 0..512 {
            let depth = bank * i as f32 / 128.;
            assert!((0. ..=depth).contains(&earthwork(depth, bank)));
        }
    }
    // Intersect two opposed 1:1 slopes at a sub-cell position.
    let height = |x: f32| 6. - x - earthwork(6. - x, 6. + x);
    for i in -6..=6 {
        let x = i as f32 * 0.25 + 0.08;
        let bend = height(x + 0.5) + height(x - 0.5) - 2. * height(x);
        assert!(bend.abs() < 0.34, "{x} {bend}");
    }
}

fn road(y: f32, grading: RoadGrading) -> TerrainStroke {
    TerrainStroke {
        id: 12,
        area: BrushPath {
            points: vec![[0., -3.], [0., 0.], [0., 3.]],
            radius: 1.,
            core: 0.5,
            spline: true,
        },
        effect: TerrainEffect::Road {
            elevations: vec![y; 3],
            grading: Some(grading),
        },
    }
}

fn fixture(y: f32) -> TerrainDocument {
    let mut doc = document();
    doc.bedrock = Some(Default::default());
    doc.layers[0].strokes.push(road(y, RoadGrading::default()));
    doc
}

#[test]
fn exfoliation_is_opt_in_repeatable_and_part_of_the_source_key() {
    let mut doc = document();
    doc.bedrock = Some(Default::default());
    doc.recipe.source = TerrainSource::Generated {
        landform: Landform {
            geology: Geology::Granite,
            datum: 5.,
            grade: [0.8, 0.2],
            relief: 1.,
            wavelength: 12.,
            detail: 0.1,
            stamps: vec![Stamp {
                area: BrushPath::circle([0., 0.], 4.),
                kind: StampKind::Deposit {
                    geology: Geology::Alluvium,
                },
            }],
        },
    };
    let flat = TerrainCook::new(doc.clone()).unwrap();
    assert_eq!(
        flat.source().tiles(),
        doc.recipe.generate().unwrap().tiles()
    );
    doc.bedrock.as_mut().unwrap().exfoliation_m = 0.72;
    let stepped = flat.update(doc.clone()).unwrap().cooked;
    assert_eq!(
        doc.generate_base().unwrap().tiles(),
        stepped.source().tiles()
    );
    assert_ne!(stepped.source().tiles(), flat.source().tiles());
    assert_eq!(
        stepped.surface().height([0., 0.]),
        flat.surface().height([0., 0.])
    );
    check_full(&stepped);
    doc.bedrock.as_mut().unwrap().joint_azimuth_deg = 85.;
    let turned = stepped.update(doc.clone()).unwrap().cooked;
    assert_ne!(stepped.source().tiles(), turned.source().tiles());
    check_full(&turned);
    doc.bedrock.as_mut().unwrap().exfoliation_m = 0.;
    assert_eq!(
        turned.update(doc).unwrap().cooked.source().tiles(),
        flat.source().tiles()
    );
}

#[test]
fn sides_meet_the_bed_outside_the_tread_and_both_ends_ease_out() {
    for y in [-2., 5.] {
        let cook = TerrainCook::new(fixture(y)).unwrap();
        let sample = |x, z| cook.surface().query([x, z]).unwrap();
        let near = sample(2., 0.);
        let at_end = sample(0., 5.);
        assert_eq!(sample(0., 0.).elevation, y);
        assert_eq!(sample(0., 3.).elevation, y);
        assert!((sample(0., -5.).elevation - y).abs() < (near.elevation - y).abs());
        assert_eq!(sample(8., 0.).elevation, 2.);
        assert!((at_end.elevation - y).abs() < (near.elevation - y).abs());
        assert!(near.elevation > y.min(2.) && near.elevation < y.max(2.));
        let state = cook.bedrock().unwrap().nearest([2., 0.]).unwrap();
        assert_eq!(state.road, 0.);
        assert_eq!(state.earthwork_m, near.elevation - 2.);
        if y < 2. {
            assert_eq!(near.soil_depth, 0.);
            assert!(near.material[0] > 0.4);
        } else {
            assert!(near.soil_depth > 1. && near.material[3] > 0.);
        }
        for i in 0..16 {
            let x = i as f32 * 0.5;
            assert!((sample(x, 0.).elevation - sample(x + 0.5, 0.).elevation).abs() < 0.95);
        }
    }
}

#[test]
fn a_stretched_end_cannot_overrun_a_short_work_envelope() {
    let mut doc = fixture(-3.);
    doc.layers[0].strokes[0] = road(
        -3.,
        RoadGrading {
            reach_m: 1.2,
            end_scale: 6.,
            ..Default::default()
        },
    );
    let bed = TerrainCook::new(doc).unwrap();
    assert_eq!(bed.surface().height([0., 4.5]), Some(-3.));
    let fade = bed.surface().height([0., 5.]).unwrap();
    assert!(fade > -3. && fade < 2.);
    assert_eq!(bed.surface().height([0., 5.5]), Some(2.));
}

#[test]
fn reserve_channels_masks_and_protected_work_even_when_cutting() {
    let mut doc = fixture(-3.);
    let layer = &mut doc.layers[0];
    layer.strokes.insert(
        0,
        TerrainStroke {
            id: 1,
            area: BrushPath {
                points: vec![[-4., 1.], [4., 1.]],
                radius: 0.4,
                core: 0.8,
                spline: false,
            },
            effect: TerrainEffect::River {
                levels: vec![1., 1.],
                depth: 0.3.into(),
                speed: 0.75.into(),
            },
        },
    );
    layer.strokes.insert(
        1,
        TerrainStroke {
            id: 2,
            area: BrushPath::circle([-2., -2.], 0.65),
            effect: TerrainEffect::Protect { value: 1. },
        },
    );
    let cook = TerrainCook::new(doc.clone()).unwrap();
    assert_eq!(cook.surface().height([-2., -2.]), Some(2.));
    assert_eq!(cook.surface().height([0., -2.]), Some(-3.));
    for x in -7..8 {
        let s = cook.surface().query([x as f32 * 0.5, 1.]).unwrap();
        assert!((s.elevation + s.river_depth - 1.).abs() < 1e-5);
        assert!((s.flow[0] - 0.75).abs() < 1e-4);
    }
    let mut ford = doc.clone();
    let TerrainEffect::Road { grading, .. } = &mut ford.layers[0].strokes[2].effect else {
        unreachable!()
    };
    *grading = None;
    let authored = TerrainCook::new(ford.clone()).unwrap();
    ford.layers[0].strokes[2] = road(
        -3.,
        RoadGrading {
            authored_crossings: true,
            ..Default::default()
        },
    );
    let extended = cook.update(ford).unwrap().cooked;
    check_full(&extended);
    for x in 9..24 {
        let p = [x, 18];
        assert_eq!(authored.surface().vertex(p), extended.surface().vertex(p));
    }
    assert_ne!(
        extended.surface().height([2., 0.]),
        authored.surface().height([2., 0.])
    );
    doc.layers[0].opacity = 0.5;
    doc.layers[0].mask = Some(BrushPath::circle([0., 0.], 2.5));
    let partial = cook.update(doc).unwrap();
    check_full(&partial.cooked);
    assert_eq!(partial.cooked.surface().height([0., 0.]), Some(-0.5));
    assert_eq!(partial.cooked.surface().height([3., 0.]), Some(2.));
}

#[test]
fn editing_the_grading_rebuilds_the_full_support_including_shared_edges() {
    let mut doc = fixture(-4.);
    doc.layers[0].strokes.insert(
        0,
        TerrainStroke {
            id: 2,
            area: BrushPath::circle([4., 0.], 1.45),
            effect: TerrainEffect::Raise { metres: 2. },
        },
    );
    doc.layers[0].strokes.insert(
        1,
        TerrainStroke {
            id: 3,
            area: BrushPath::circle([4., 0.], 1.7),
            effect: TerrainEffect::Smooth,
        },
    );
    let before = TerrainCook::new(doc.clone()).unwrap();
    let mut changed = doc.clone();
    changed.layers[0].strokes[2] = road(
        -4.,
        RoadGrading {
            cut_tangent: 0.6,
            ..Default::default()
        },
    );
    let update = before.update(changed.clone()).unwrap();
    let full = TerrainCook::new(changed).unwrap();
    assert_ne!(
        update.cooked.surface().height([4.5, 0.]),
        before.surface().height([4.5, 0.])
    );
    assert_eq!(update.cooked.surface().tiles(), full.surface().tiles());
    assert_eq!(update.cooked.bedrock(), full.bedrock());
    let undone = update.cooked.update(doc.clone()).unwrap().cooked;
    assert_eq!(undone.surface().tiles(), before.surface().tiles());
    assert_eq!(undone.bedrock(), before.bedrock());
    for p in [
        RoadGrading {
            reach_m: f32::NAN,
            ..Default::default()
        },
        RoadGrading {
            cut_tangent: 0.,
            ..Default::default()
        },
        RoadGrading {
            fill_tangent: -1.,
            ..Default::default()
        },
        RoadGrading {
            end_scale: 10.,
            ..Default::default()
        },
    ] {
        doc.layers[0].strokes[2] = road(0., p);
        assert!(doc.validate().is_err());
    }
}
