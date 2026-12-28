use super::*;
use TerrainOperation::*;
mod bedrock;
mod detail;
mod forest;
mod generation;
mod grading;
mod granite;
mod outcrops;
use sashiko_terrain::GridSpec;

fn document() -> TerrainDocument {
    let grid = GridSpec {
        origin: [-16, -16],
        spacing_mm: 500,
        tile_cells: 8,
        tiles: [4, 4],
    }
    .try_into()
    .unwrap();
    let mut doc = TerrainDocument::new(TerrainRecipe {
        grid,
        seed: 42,
        erosion: Erosion::default(),
        source: TerrainSource::Uniform {
            sample: TerrainSample::soil(2.),
        },
    });
    doc.layers.push(TerrainLayer::new(1, "base"));
    doc
}
fn draw(layer: u64, id: u64, at: [f32; 2], radius: f32, effect: TerrainEffect) -> TerrainOperation {
    Draw {
        layer,
        stroke: TerrainStroke {
            id,
            area: BrushPath::circle(at, radius),
            effect,
        },
    }
}
fn check_full(c: &TerrainCook) {
    let json = serde_json::to_vec(c.document()).unwrap();
    let fresh = TerrainCook::new(serde_json::from_slice(&json).unwrap()).unwrap();
    assert_eq!(fresh.surface().tiles(), c.surface().tiles());
}

#[test]
fn masked_layers_restore_lock_and_stale_ids() {
    let source = TerrainCook::new(document()).unwrap();
    let raised = draw(1, 42, [0., 0.], 4., TerrainEffect::Raise { metres: 4. });
    let c = source
        .apply(&[
            raised.clone(),
            Opacity {
                layer: 1,
                value: 0.5,
            },
            Mask {
                layer: 1,
                mask: Some(BrushPath::circle([0., 0.], 2.)),
            },
            Lock {
                layer: 1,
                locked: true,
            },
        ])
        .unwrap()
        .cooked;
    assert_eq!(c.surface().height([0., 0.]), Some(4.));
    assert_eq!(c.surface().height([2., 0.]), Some(2.));
    assert!(c.apply(&[Delete { layer: 1 }]).is_err());
    assert!(
        c.apply(&[
            Lock {
                layer: 1,
                locked: false
            },
            raised
        ])
        .is_err()
    );
    assert!(c.document().layers[0].locked);
    let d = c
        .apply(&[
            Duplicate {
                layer: 1,
                copy: 2,
                name: "test".into(),
            },
            Add {
                layer: 3,
                name: "restore".into(),
            },
            draw(3, 1, [0.; 2], 1., TerrainEffect::Restore),
        ])
        .unwrap()
        .cooked;
    assert_eq!(d.surface().height([0.; 2]), Some(2.));
    let e = d.apply(&[Move { layer: 3, index: 0 }]).unwrap().cooked;
    assert_eq!(e.surface().height([0.; 2]), Some(6.));
    let f = e
        .apply(&[
            Enable {
                layer: 2,
                enabled: false,
            },
            Rename {
                layer: 2,
                name: "off".into(),
            },
        ])
        .unwrap()
        .cooked;
    assert_eq!(f.surface().tiles(), c.surface().tiles());
    for cook in [&c, &d, &e, &f] {
        check_full(cook);
    }
}

#[test]
fn differential_cook_reuses_tiles_and_smooth_dependencies_cross_seams() {
    let initial = TerrainCook::new(document()).unwrap();
    let local = initial
        .apply(&[draw(
            1,
            1,
            [-6., -6.],
            0.5,
            TerrainEffect::Lower { metres: 2. },
        )])
        .unwrap();
    assert_eq!(local.recomputed, [[0, 0]]);
    assert!(Arc::ptr_eq(
        &initial.surface().tiles()[1],
        &local.cooked.surface().tiles()[1]
    ));
    assert_eq!(initial.surface().height([-6.; 2]), Some(2.));
    let mut c = local.cooked;
    let mut history = Vec::new();
    for i in 2..35 {
        let effect = match i % 6 {
            0 => TerrainEffect::Smooth,
            1 => TerrainEffect::Raise { metres: 0.35 },
            2 => TerrainEffect::Paint {
                material: [122, 21, 0, 112],
            },
            3 => TerrainEffect::Protect { value: 0.8 },
            4 => TerrainEffect::Flatten { elevation: 0.81 },
            _ => TerrainEffect::Restore,
        };
        let at = [((i * 5) % 17) as f32 - 8., ((i * 11) % 17) as f32 - 8.];
        let update = c.apply(&[draw(1, i, at, 2.9, effect)]).unwrap();
        check_full(&update.cooked);
        history.push(c);
        c = update.cooked;
    }
    for prior in history.iter().rev() {
        c = c.update(prior.document().clone()).unwrap().cooked;
        assert_eq!(c.surface().tiles(), prior.surface().tiles());
    }
}

#[test]
fn protected_road_and_downhill_river_share_control_points() {
    let mut doc = document();
    let area = BrushPath {
        points: vec![[-7., -3.], [0., 0.], [7., 3.]],
        core: 0.4,
        radius: 1.5,
        spline: true,
    };
    let action = |id, effect| Draw {
        layer: 1,
        stroke: TerrainStroke {
            id,
            area: area.clone(),
            effect,
        },
    };
    doc = doc
        .apply(&[
            action(
                1,
                TerrainEffect::Road {
                    elevations: vec![3., 2.5, 2.],
                    grading: None,
                },
            ),
            draw(1, 2, [0.; 2], 1., TerrainEffect::Protect { value: 1. }),
        ])
        .unwrap();
    let c = TerrainCook::new(doc).unwrap();
    assert!(
        c.apply(&[action(
            3,
            TerrainEffect::River {
                levels: vec![2., 1., 2.],
                depth: 0.4.into(),
                speed: 1.0.into()
            }
        )])
        .is_err()
    );
    let r = c
        .apply(&[action(
            3,
            TerrainEffect::River {
                levels: vec![2., 1., 0.],
                depth: 0.4.into(),
                speed: 1.0.into(),
            },
        )])
        .unwrap()
        .cooked;
    let q = r.surface().query([7., 3.]).unwrap();
    assert_eq!(q.elevation, -0.4);
    assert_eq!(q.river_depth, 0.4);
    assert!(q.flow[0] > 0.);
    assert_eq!(r.surface().height([0.; 2]), Some(2.5));
    check_full(&r);
}

#[test]
fn river_profile_uses_the_same_stations_for_depth_velocity_and_level() {
    use RiverProfile::Knots;
    let source = TerrainCook::new(document()).unwrap();
    let draw = |depth, speed| Draw {
        layer: 1,
        stroke: TerrainStroke {
            id: 1,
            area: BrushPath {
                points: vec![[-6., 0.], [0., 0.], [6., 0.]],
                core: 0.4,
                radius: 2.,
                spline: false,
            },
            effect: TerrainEffect::River {
                levels: vec![1.5, 1., 0.75],
                depth,
                speed,
            },
        },
    };
    for (depth, speed) in [
        (Knots(vec![0.5, 0.3]), 1.0.into()),
        (0.5.into(), Knots(vec![])),
        (Knots(vec![0.4, 0., 0.35]), 1.0.into()),
        (0.5.into(), Knots(vec![1., -0.1, 1.])),
        (0.5.into(), Knots(vec![1., f32::NAN, 1.])),
    ] {
        assert!(source.apply(&[draw(depth, speed)]).is_err());
    }
    let layered = source
        .apply(&[draw(Knots(vec![0.5, 0.25, 0.75]), Knots(vec![1., 2., 0.5]))])
        .unwrap()
        .cooked;
    for (x, depth, level, speed) in [
        (-6., 0.5, 1.5, 1.),
        (-3., 0.375, 1.25, 1.5),
        (0., 0.25, 1., 2.),
        (3., 0.5, 0.875, 1.25),
        (6., 0.75, 0.75, 0.5),
    ] {
        let q = layered.surface().query([x, 0.]).unwrap();
        assert!((q.river_depth - depth).abs() < 1e-6);
        assert!((q.elevation + depth - level).abs() < 1e-6);
        assert!((q.flow[0] - speed).abs() < 1e-6 && q.flow[1].abs() < 1e-6);
    }
    check_full(&layered);
}

#[test]
fn ground_strokes_cross_seams_without_changing_geometry_or_drainage() {
    let mut c = TerrainCook::new(document()).unwrap();
    let stroke = |id, style, strength| {
        draw(
            1,
            id,
            [0., 0.],
            2.,
            TerrainEffect::GroundCover { style, strength },
        )
    };
    for (i, k) in default_palette().map(|m| m.id).into_iter().enumerate() {
        let change = c.apply(&[stroke(1 + i as u64, Some(k), 1.)]).unwrap();
        assert_eq!(change.changes.samples.len(), 4);
        assert!(change.changes.collision.is_empty() && change.changes.drainage.is_empty());
        c = change.cooked;
        check_full(&c);
        assert_eq!(c.surface().query([0., 0.]).unwrap().cover[i], 1.);
    }
    let partial = c.apply(&[stroke(6, None, 0.5)]).unwrap().cooked;
    assert!((partial.surface().query([0., 0.]).unwrap().cover[4] - 0.5).abs() < 0.003);
    let clear = partial.apply(&[stroke(7, None, 1.)]).unwrap().cooked;
    assert_eq!(clear.surface().query([0., 0.]).unwrap().cover, [0.; 5]);
    assert!(clear.apply(&[stroke(8, None, 1.1)]).is_err());
    check_full(&clear);
}

#[test]
fn painted_ids_survive_reordering_and_missing_materials_block_install() {
    let c = TerrainCook::new(document())
        .unwrap()
        .apply(&[draw(
            1,
            1,
            [0., 0.],
            2.,
            TerrainEffect::GroundCover {
                style: Some("moss".into()),
                strength: 1.,
            },
        )])
        .unwrap()
        .cooked;
    let _ = c.prepared().unwrap();
    let mut d = c.document().clone();
    d.palette.swap(0, 3);
    let moved = c.update(d.clone()).unwrap().cooked;
    assert_eq!(
        moved.surface().query([0., 0.]).unwrap().cover,
        [1., 0., 0., 0., 0.]
    );
    assert!(
        c.prepared()
            .unwrap()
            .detail
            .shares_geometry(&moved.prepared().unwrap().detail)
    );
    check_full(&moved);
    d.palette[0].id = "changed".into();
    assert!(moved.update(d).is_err());
}

#[test]
fn inspector_uses_composited_protection() {
    let source = TerrainCook::new(document()).unwrap();
    let edit = source
        .apply(&[
            draw(1, 42, [0., 0.], 4., TerrainEffect::Protect { value: 0.8 }),
            Opacity {
                layer: 1,
                value: 0.5,
            },
            Mask {
                layer: 1,
                mask: Some(BrushPath::circle([0., 0.], 2.)),
            },
        ])
        .unwrap()
        .cooked;
    assert_eq!(edit.protection([0., 0.]), Some(0.4));
    assert_eq!(edit.protection([2., 0.]), Some(0.));
    assert_eq!(edit.protection([60., 60.]), None);
}

#[test]
fn planting_stroke_respects_masks_and_sweeps_between_pointer_samples() {
    let brush = planting::PlantBrush {
        asset: "fern".into(),
        density: 5.,
        ..Default::default()
    };
    let cook = TerrainCook::new(document())
        .unwrap()
        .apply(&[draw(
            1,
            42,
            [0., 0.],
            1.,
            TerrainEffect::Protect { value: 1. },
        )])
        .unwrap()
        .cooked;
    let path = [[-6., 0.], [6., 0.]];
    assert!(brush.stamp(&cook, &[[0., 0.]], 1., false, false).is_err());
    let planted = brush.stamp(&cook, &path, 1., true, false).unwrap();
    assert_eq!(planted, brush.stamp(&cook, &path, 1., true, false).unwrap());
    assert!(planted.scene.plants.iter().any(|p| p.xz[0].abs() < 3.));
    for (i, p) in planted.scene.plants.iter().enumerate() {
        assert_eq!(cook.protection(p.xz), Some(0.));
        assert!(
            planted.scene.plants[..i]
                .iter()
                .all(|q| planting::distance(p.xz, q.xz) >= brush.spacing)
        );
    }
    let edited = TerrainCook::new(planted).unwrap();
    assert_eq!(cook.surface().tiles(), edited.surface().tiles());
    assert_eq!(
        brush.stamp(&edited, &path, 1., false, true).unwrap(),
        *cook.document()
    );
}
