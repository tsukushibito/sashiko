use super::*;
use sashiko_terrain::BedrockMap;

fn generated() -> TerrainDocument {
    let mut doc = document();
    doc.recipe.source = TerrainSource::Generated {
        landform: Landform {
            geology: Geology::Granite,
            datum: 3.,
            grade: [0.12, -0.05],
            relief: 4.,
            wavelength: 9.,
            detail: 0.6,
            stamps: vec![Stamp {
                area: BrushPath::circle([0., 0.], 2.),
                kind: StampKind::Deposit {
                    geology: Geology::Alluvium,
                },
            }],
        },
    };
    doc.recipe.erosion.steps = 9;
    doc.rivers = Some(RiverSettings {
        stride: 2,
        min_catchment_m2: None,
        width_m: 1.,
        depth_m: 0.3,
        speed_m_s: 1.,
    });
    doc
}

#[test]
fn geology_does_not_rewrite_the_bed_and_records_both_sides_of_transport() {
    let mut doc = generated();
    let legacy = TerrainCook::new(doc.clone()).unwrap();
    assert!(legacy.bedrock().is_none());
    assert!(!serde_json::to_string(&doc).unwrap().contains("bedrock"));
    doc.bedrock = Some(Default::default());
    let tracked = legacy.update(doc.clone()).unwrap().cooked;
    let map = tracked.bedrock().unwrap();
    assert_eq!(tracked.surface().tiles(), legacy.surface().tiles());
    assert_eq!(map.nearest([0., 0.]).unwrap().geology, Geology::Alluvium);
    assert_eq!(map.nearest([-8., 8.]).unwrap().geology, Geology::Granite);
    assert!(map.nearest([8.01, 8.]).is_none());
    assert!(map.nearest([f32::NAN, 0.]).is_none());
    let g = map.grid();
    let [w, d] = g.dimensions();
    let (mut removed, mut arrived, mut both) = (0., 0., 0);
    for j in 0..d {
        for i in 0..w {
            let q = map.nearest(g.world([i, j])).unwrap();
            removed += f64::from(q.eroded_m);
            arrived += f64::from(q.deposited_m);
            both += usize::from(q.eroded_m > 0. && q.deposited_m > 0.);
            assert!(q.catchment_m2 > 0. && q.valid());
        }
    }
    let report = tracked.erosion();
    let area = f64::from(g.spacing()).powi(2);
    assert!(both > 0);
    assert!((removed * area - report.eroded_m3 - report.slumped_m3).abs() < 1e-5);
    assert!((arrived * area - report.deposited_m3 - report.slumped_m3).abs() < 1e-5);
    let rebuilt = TerrainCook::new(doc).unwrap();
    assert_eq!(map, rebuilt.bedrock().unwrap());
    let mut tiles: Vec<_> = g.tiles().map(|id| map.tile(id).unwrap().clone()).collect();
    Arc::make_mut(&mut tiles[1])[0].weathering = 0.99;
    assert!(BedrockMap::from_tiles(g, tiles).is_err());
}

#[test]
fn masked_cut_and_upstream_edits_match_a_clean_cook() {
    let mut doc = generated();
    doc.bedrock = Some(Default::default());
    let original = TerrainCook::new(doc).unwrap();
    let road = Draw {
        layer: 1,
        stroke: TerrainStroke {
            id: 5,
            area: BrushPath {
                points: vec![[-1., -3.], [-1., 3.]],
                radius: 1.2,
                core: 0.5,
                spline: false,
            },
            effect: TerrainEffect::Road {
                elevations: vec![-2., -2.],
                grading: None,
            },
        },
    };
    let u = original
        .apply(&[
            draw(1, 4, [-1., -1.], 1., TerrainEffect::Protect { value: 1. }),
            road,
            Opacity {
                layer: 1,
                value: 0.7,
            },
        ])
        .unwrap();
    let map = u.cooked.bedrock().unwrap();
    assert!(!u.changes.bedrock.is_empty());
    let q = map.nearest([-1., 0.]).unwrap();
    assert!(q.earthwork_m < 0. && (q.road - 0.7).abs() < 1e-6);
    assert_eq!(map.nearest([-1., -1.]).unwrap().road, 0.);
    assert_eq!(map.nearest([-1., -1.]).unwrap().protection, 0.7);
    assert_eq!(
        u.cooked.bedrock(),
        TerrainCook::new(u.cooked.document().clone())
            .unwrap()
            .bedrock()
    );
    let undo = u.cooked.update(original.document().clone()).unwrap();
    assert_eq!(undo.cooked.bedrock(), original.bedrock());
}

#[test]
fn local_protection_only_dirties_the_touched_patch_and_settings_validate() {
    let mut doc = document();
    doc.bedrock = Some(Default::default());
    let cook = TerrainCook::new(doc.clone()).unwrap();
    let u = cook
        .apply(&[draw(
            1,
            3,
            [6., 6.],
            0.8,
            TerrainEffect::Protect { value: 1. },
        )])
        .unwrap();
    assert_eq!(u.changes.bedrock, [[3, 3]]);
    assert!(u.changes.samples.is_empty());
    assert!(Arc::ptr_eq(
        cook.bedrock().unwrap().tile([0, 0]).unwrap(),
        u.cooked.bedrock().unwrap().tile([0, 0]).unwrap()
    ));
    doc.bedrock.as_mut().unwrap().joint_spacing_m = 0.;
    assert!(cook.update(doc).is_err());
}
