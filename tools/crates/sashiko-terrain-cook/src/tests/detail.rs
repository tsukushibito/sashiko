use super::*;
use sashiko_terrain::TerrainDetail;

fn road(x: f32) -> TerrainStroke {
    TerrainStroke {
        id: 1,
        area: BrushPath {
            points: vec![[x, -6.], [x, 6.]],
            radius: 1.6,
            core: 0.55,
            spline: false,
        },
        effect: TerrainEffect::Road {
            elevations: vec![2., 2.],
            grading: None,
        },
    }
}
fn detail(c: &TerrainCook) -> TerrainDetail {
    c.detail(100_000).unwrap()
}
#[test]
fn narrow_trail_follows_grade_without_smearing_compaction_to_the_grid() {
    let mut doc = document();
    let trail = |x| {
        let mut s = road(x);
        s.area.radius = 0.21;
        s.effect = TerrainEffect::Footpath { depth_m: 0.036 };
        s
    };
    doc.layers[0].strokes.push(trail(-0.25));
    let cook = TerrainCook::new(doc).unwrap();
    let a = detail(&cook);
    let middle = a.sample_at([-0.25, 0.125]).unwrap();
    assert!(middle.compaction > 0.65 && (1.95..1.98).contains(&middle.elevation));
    assert_eq!(a.sample_at([0., 0.125]).unwrap().compaction, 0.);
    assert_eq!(a.base().height([-0.25, 0.125]), Some(2.));
    let step = cook
        .apply(&[Replace {
            layer: 1,
            stroke: trail(0.75),
        }])
        .unwrap();
    let b = detail(&step.cooked);
    assert_eq!(b.sample_at([-0.25, 0.125]).unwrap().compaction, 0.);
    assert!(b.sample_at([0.75, 0.125]).unwrap().compaction > 0.65);
    let mut invalid = trail(0.);
    invalid.effect = TerrainEffect::Footpath { depth_m: -0.1 };
    assert!(
        cook.apply(&[Replace {
            layer: 1,
            stroke: invalid
        }])
        .is_err()
    );
}
fn compare(a: &TerrainDetail, b: &TerrainDetail) {
    for id in a.base().grid().tiles() {
        assert_eq!(a.tile(id), b.tile(id));
    }
}

#[test]
fn soft_wide_treads_share_road_triangles_but_sharp_edges_stay_fine() {
    let mut doc = document();
    let mut lane = road(0.);
    doc.layers[0].strokes.push(lane.clone());
    let triangles = |doc: &TerrainDocument| {
        let surface = detail(&TerrainCook::new(doc.clone()).unwrap());
        surface
            .base()
            .grid()
            .tiles()
            .map(|id| surface.tile(id).unwrap().triangles().len())
            .sum::<usize>()
    };
    let graded = triangles(&doc);
    lane.id = 2;
    lane.area.radius = 0.65;
    lane.effect = TerrainEffect::Footpath { depth_m: 0.029 };
    doc.layers[0].strokes.push(lane);
    assert_eq!(triangles(&doc), graded);
    doc.layers[0].strokes[1].area.core = 0.9;
    assert!(triangles(&doc) > graded);
    doc.layers[0].strokes[1].area.core = 0.25;
    doc.layers[0].strokes[1].area.radius = 0.21;
    assert!(triangles(&doc) > graded);
}

#[test]
fn a_graded_footpath_replaces_both_wheel_grooves_including_their_outer_rims() {
    let mut doc = document();
    let mut lane = road(0.);
    let mut tread = lane.clone();
    tread.id = 2;
    tread.area.radius = 0.49;
    tread.effect = TerrainEffect::Footpath { depth_m: 0.035 };
    doc.layers[0].strokes.push(lane.clone());
    let original = TerrainCook::new(doc.clone()).unwrap();
    let old = detail(&original);
    lane.effect = TerrainEffect::Road {
        elevations: vec![2., 2.],
        grading: Some(RoadGrading {
            wheel_ruts: false,
            ..Default::default()
        }),
    };
    doc.layers[0].strokes = vec![lane, tread];
    let updated = original.update(doc.clone()).unwrap().cooked;
    let walked = detail(&updated);
    compare(&walked, &detail(&TerrainCook::new(doc).unwrap()));
    for sign in [-1., 1.] {
        assert!(old.sample_at([sign * 0.625, 0.]).unwrap().compaction > 0.8);
        for i in 4..=12 {
            let sample = walked.sample_at([sign * i as f32 * 0.125, 0.]).unwrap();
            assert_eq!(sample.compaction, 0.);
            assert_eq!(sample.elevation, 2.);
        }
    }
    let middle = walked.sample_at([0., 0.]).unwrap();
    assert!(middle.compaction > 0.65 && (1.95..1.98).contains(&middle.elevation));
}

#[test]
fn moving_a_road_updates_old_and_new_tiles_and_respects_drainage() {
    let mut doc = document();
    doc.rivers = Some(RiverSettings {
        stride: 4,
        min_catchment_m2: None,
        width_m: 1.,
        depth_m: 0.2,
        speed_m_s: 0.3,
    });
    doc.layers[0].strokes.push(road(-1.));
    let c = TerrainCook::new(doc.clone()).unwrap();
    let old = detail(&c);
    let step = c
        .apply(&[Replace {
            layer: 1,
            stroke: road(2.5),
        }])
        .unwrap()
        .cooked;
    let edited = detail(&step);
    let changes = edited.changes_from(&old);
    assert!(changes.collision.contains(&[1, 1]) && changes.collision.contains(&[2, 2]));
    for (a, b) in [(-0.375, 3.125), (-1.625, 1.875)] {
        let track = |d: &TerrainDetail, x| d.sample_at([x, 0.]).unwrap();
        assert!(track(&old, a).elevation < 1.975 && track(&old, a).compaction > 0.8);
        assert_eq!(track(&edited, a).elevation, 2.);
        assert_eq!(track(&edited, a).compaction, 0.);
        assert!(track(&edited, b).elevation < 1.975 && track(&edited, b).compaction > 0.8);
    }
    let map = step.hydrology().unwrap();
    for (i, cell) in map.cells().iter().enumerate() {
        assert_eq!(edited.height(map.center(i)), Some(cell.elevation));
    }
    compare(
        &edited,
        &detail(&TerrainCook::new(step.document().clone()).unwrap()),
    );
    compare(&old, &detail(&step.update(doc).unwrap().cooked));
}

#[test]
fn masks_opacity_protection_history_and_paint_use_the_same_recipe_order() {
    let mut doc = document();
    let p = [0.625, 0.];
    doc.layers[0].strokes.push(road(0.));
    doc.layers.push(TerrainLayer::new(2, "edit"));
    let c = TerrainCook::new(doc).unwrap();
    let old = detail(&c);
    let apply = |ops: Vec<TerrainOperation>| detail(&c.apply(&ops).unwrap().cooked);
    let height = old.height(p).unwrap();
    assert!(height < 1.97);
    let half = apply(vec![Opacity {
        layer: 1,
        value: 0.5,
    }]);
    assert!((half.height(p).unwrap() - (height + 2.) * 0.5).abs() < 1e-5);
    let paint = apply(vec![draw(
        2,
        1,
        p,
        1.,
        TerrainEffect::Paint {
            material: [0, 0, 0, 255],
        },
    )]);
    assert!(paint.changes_from(&old).collision.is_empty());
    compare(&paint, &old);
    for edit in [
        TerrainEffect::Smooth,
        TerrainEffect::Restore,
        TerrainEffect::Flatten { elevation: 2. },
        TerrainEffect::Raise { metres: 0.2 },
    ] {
        let result = apply(vec![draw(2, 1, p, 2., edit)]);
        assert!(result.height(p).unwrap() >= 2. - 1e-6);
        assert_eq!(result.sample_at(p).unwrap().compaction, 0.);
    }
    let mask = apply(vec![Mask {
        layer: 1,
        mask: Some(BrushPath::circle([2., 4.], 1.)),
    }]);
    assert_eq!(mask.height(p), Some(2.));
    let protected = apply(vec![
        draw(2, 1, p, 1., TerrainEffect::Protect { value: 1. }),
        Move { layer: 2, index: 0 },
    ]);
    assert_eq!(protected.height(p), Some(2.));
}

#[test]
fn a_road_missed_by_all_lattice_vertices_still_invalidates_contacts() {
    let c = TerrainCook::new(document()).unwrap();
    let mut s = road(0.25);
    s.area.radius = 0.2;
    let change = c
        .apply(&[Draw {
            layer: 1,
            stroke: s,
        }])
        .unwrap();
    assert!(change.changes.samples.is_empty());
    c.prepared().unwrap();
    compare(
        &change.cooked.prepared_after(&c).unwrap().detail,
        &detail(&change.cooked),
    );
    let changed = detail(&change.cooked).changes_from(&detail(&c));
    assert!(!changed.collision.is_empty() && !changed.shading.is_empty());
    assert!(changed.drainage.is_empty());
}

#[test]
fn edited_relief_matches_a_clean_bake_across_seams_and_undo() {
    let mut doc = document();
    doc.rivers = Some(RiverSettings {
        stride: 4,
        min_catchment_m2: None,
        width_m: 1.,
        depth_m: 0.2,
        speed_m_s: 0.3,
    });
    doc.layers[0].strokes.push(road(0.));
    let mut prior = TerrainCook::new(doc.clone()).unwrap();
    prior.prepared().unwrap();
    let mut changes = Vec::new();
    let mut edited = doc.clone();
    for op in [
        draw(1, 2, [-0.3, 0.], 1.5, TerrainEffect::Raise { metres: 0.6 }),
        draw(
            1,
            3,
            [4.25, 4.25],
            0.35,
            TerrainEffect::Lower { metres: 0.4 },
        ),
        Replace {
            layer: 1,
            stroke: road(-3.7),
        },
        Opacity {
            layer: 1,
            value: 0.6,
        },
    ] {
        edited = edited.apply(&[op]).unwrap();
        changes.push(edited.clone());
    }
    changes.push(doc);
    for document in changes {
        let next = prior.update(document.clone()).unwrap().cooked;
        let fast = next.prepared_after(&prior).unwrap();
        let reference = TerrainCook::new(document).unwrap();
        let clean = reference.prepared().unwrap();
        compare(&fast.detail, &clean.detail);
        assert!(fast.pools.as_ref().unwrap().encode() == clean.pools.as_ref().unwrap().encode());
        prior = next;
    }
}

#[test]
fn concurrent_drainage_and_reversible_bed_match_checked_rebuilds() {
    let mut doc = document();
    doc.rivers = Some(RiverSettings {
        stride: 4,
        min_catchment_m2: None,
        width_m: 1.,
        depth_m: 0.2,
        speed_m_s: 0.3,
    });
    let base = TerrainCook::new(doc.clone()).unwrap();
    let original = base.prepared().unwrap();
    let mut prior = base.clone();
    for k in 0..4 {
        let edit = draw(
            1,
            k + 1,
            [-0.45 + k as f32 * 0.3, 0.],
            1.65,
            TerrainEffect::Raise { metres: 0.42 },
        );
        let next = prior.apply(&[edit]).unwrap().cooked;
        assert!(!next.reuse_bed(&base));
        let river = next
            .prepare_edit(&prior, |detail, map, river| {
                assert_eq!(detail.base().grid(), map.grid());
                river.triangles().collect::<Vec<_>>()
            })
            .unwrap()
            .unwrap();
        let clean = TerrainCook::new(next.document().clone()).unwrap();
        let fast = next.prepared().unwrap();
        let reference = clean.prepared().unwrap();
        compare(&fast.detail, &reference.detail);
        let pools = reference.pools.as_ref().unwrap();
        assert!(river.into_iter().eq(pools.river().triangles()));
        assert!(fast.pools.as_ref().unwrap().encode() == pools.encode());
        assert!(
            next.prepare_edit(&prior, |_, _, _| panic!("already prepared"))
                .unwrap()
                .is_none()
        );
        prior = next;
    }
    let undo = prior.update(doc).unwrap().cooked;
    assert!(undo.reuse_bed(&base));
    let restored = undo.prepared().unwrap();
    assert!(restored.detail.shares_geometry(&original.detail));
    assert!(std::sync::Arc::ptr_eq(
        restored.pools.as_ref().unwrap(),
        original.pools.as_ref().unwrap()
    ));
    assert!(restored.detail.base().generation() > original.detail.base().generation());
    assert_eq!(
        restored.detail.base().generation(),
        undo.surface().generation()
    );
}
