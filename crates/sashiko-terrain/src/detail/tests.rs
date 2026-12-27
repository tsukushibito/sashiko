use super::*;
use crate::HydrologyMap;
use crate::{GridSpec, TerrainSample};

fn base() -> TerrainSnapshot {
    let g = GridSpec {
        origin: [-3, -4],
        spacing_mm: 315,
        tile_cells: 3,
        tiles: [2, 2],
    }
    .try_into()
    .unwrap();
    TerrainSnapshot::from_fn(g, 1, |_| TerrainSample::soil(0.)).unwrap()
}

#[test]
fn rigid_tree_contacts_the_downhill_face_without_following_a_cliff() {
    use crate::{Plant, TreeGrove};
    let grid = base().grid();
    let xz = grid.world([3, 3]);
    let tree = Plant {
        id: 1,
        asset: "pine".to_owned(),
        xz,
        yaw: 0.,
        scale: 1.25,
        trunk: 0.18,
    };
    let radius = tree.scale * tree.trunk;
    let anchor = |slope: f32| {
        let bed = TerrainSnapshot::from_fn(grid, 1, |ij| {
            TerrainSample::soil(2. + (grid.world(ij)[0] - xz[0]) * slope)
        })
        .unwrap();
        let ground = TerrainDetail::sample(
            &bed,
            1000,
            |_| DetailLevel::Base,
            |p| GroundRelief {
                elevation: 2. + (p.world[0] - xz[0]) * slope,
                compaction: 0.,
            },
        )
        .unwrap();
        TreeGrove::foundation(&ground, &tree).unwrap()
    };
    let flat = 2. - TreeGrove::INSET * tree.scale;
    assert!((anchor(0.) - flat).abs() < 1e-6);
    assert!((anchor(-0.5) - (flat - radius * 0.75)).abs() < 1e-5);
    assert!((anchor(7.) - (flat - radius * 1.65)).abs() < 1e-5);
}

fn shaped(p: DetailSite) -> GroundRelief {
    let [x, z] = p.world;
    GroundRelief {
        elevation: 0.06 * (x * 8. + z).sin(),
        compaction: 0.25,
    }
}

#[test]
fn fine_and_fan_share_edges_at_a_four_tile_corner() {
    let src = base();
    let level = |p: [usize; 2]| match p {
        [2, 2] | [3, 3] => DetailLevel::Eighth,
        [3, 2] | [4, 3] => DetailLevel::Quarter,
        _ => DetailLevel::Base,
    };
    let s = TerrainDetail::sample(&src, 1000, level, shaped).unwrap();
    let mut edges = BTreeMap::new();
    let mut normals = BTreeMap::new();
    for id in src.grid().tiles() {
        let t = s.tile(id).unwrap();
        for (&v, &n) in t.vertices().iter().zip(t.normals()) {
            let key = v.to_array().map(f32::to_bits);
            if let Some(old) = normals.insert(key, n) {
                assert_eq!(old, n);
            }
            assert!(n.y() > 0.);
            assert!((v.y() - s.height([v.x(), v.z()]).unwrap()).abs() < 1e-6);
        }
        for face in t.triangles() {
            let [a, b, c] = face.map(|v| t.vertices()[v as usize]);
            let center = (a + b + c) / 3.;
            assert!((center.y() - s.height([center.x(), center.z()]).unwrap()).abs() < 1e-6);
            for (a, b) in [(a, b), (b, c), (c, a)] {
                let mut key = [a, b].map(|p| p.to_array().map(f32::to_bits));
                key.sort();
                *edges.entry(key).or_insert(0) += 1;
            }
        }
    }
    let bounds = src.grid().bounds();
    for ([a, b], count) in edges {
        let outside = bounds.iter().any(|p| {
            (a[0] == b[0] && a[0] == p[0].to_bits()) || (a[2] == b[2] && a[2] == p[1].to_bits())
        });
        assert_eq!(count, if outside { 1 } else { 2 });
    }
    assert!(s.height([f32::NAN, 0.]).is_none());
    assert!(s.height([0., 3.]).is_none());
    assert!(s.cell([6, 4]).is_none());
}

#[test]
fn budget_includes_transition_triangles_and_bad_relief_cannot_publish() {
    let src = base();
    // 36 cells, one 4x4 patch, four 7-triangle transition fans.
    let refine = |p| {
        if p == [2, 2] {
            DetailLevel::Quarter
        } else {
            DetailLevel::Base
        }
    };
    let count = 31 * 2 + 32 + 4 * 7;
    assert!(TerrainDetail::sample(&src, count - 1, refine, |_| panic!()).is_err());
    let detail = TerrainDetail::sample(&src, count, refine, shaped).unwrap();
    assert!(
        TerrainDetail::sample(&src, count, refine, |_| GroundRelief {
            elevation: f32::INFINITY,
            compaction: 0.
        })
        .is_err()
    );
    let plain = TerrainDetail::sample(&src, count, |_| DetailLevel::Base, shaped).unwrap();
    let diff = detail.changes_from(&plain);
    assert!(diff.samples.is_empty() && diff.drainage.is_empty());
    assert_eq!(diff.collision.len(), 4);
    assert_eq!(diff.shading.len(), 4);
}

#[test]
fn the_same_basin_sheet_fills_and_recedes_without_wetting_a_separate_pit() {
    let g: TerrainGrid = GridSpec {
        origin: [-8; 2],
        spacing_mm: 500,
        tile_cells: 8,
        tiles: [2; 2],
    }
    .try_into()
    .unwrap();
    let src = TerrainSnapshot::from_fn(g, 1, |ij| {
        let [x, z] = g.world(ij);
        TerrainSample::soil(x.hypot(z).min(2.))
    })
    .unwrap();
    let map = HydrologyMap::build(&src, 2).unwrap();
    let seed = map.index([0.5, 0.5]).unwrap();
    let detail = TerrainDetail::sample(
        &src,
        10_000,
        |_| DetailLevel::Quarter,
        |site| {
            let [x, z] = site.world;
            // A narrow, isolated pit on the dry side of a raised ridge.
            let elevation = if x > 1. {
                if (x - 1.5).hypot(z) < 0.2 { 0. } else { 2.5 }
            } else {
                x.hypot(z)
            };
            GroundRelief {
                elevation,
                compaction: 0.,
            }
        },
    )
    .unwrap();
    let sheet = detail.basin(&map, seed).unwrap();
    let seen = |p, level| sheet.visible_height(detail.hit(p).unwrap(), level);
    assert_eq!(seen([1.5, 0.], 1.85), None);
    assert_eq!(seen([0., 0.], 0.), None);
    for level in [0.1, 0.9, 1.3, 0.9, 0.1] {
        for step in -14..=5 {
            let x = step as f32 * 0.087;
            assert_eq!(seen([x, 0.], level), (x.abs() < level).then_some(level));
        }
    }
    assert!(detail.basin(&map, usize::MAX).is_err());
}

#[test]
fn a_river_on_detailed_banks_exposes_only_the_rendered_faces() {
    let grid = base().grid();
    let src = TerrainSnapshot::from_fn(grid, 1, |[x, _]| {
        let mut q = TerrainSample::soil(if x == 3 { 0. } else { 1. });
        if x == 3 {
            q.river_depth = 0.42;
        }
        q
    })
    .unwrap();
    let detail = TerrainDetail::sample(
        &src,
        2000,
        |_| DetailLevel::Quarter,
        |s| GroundRelief {
            elevation: src.height(s.world).unwrap(),
            compaction: 0.,
        },
    )
    .unwrap();
    let sheet = detail.river();
    let mut visible = 0;
    for [a, b, c] in sheet.triangles() {
        let q = (a + b + c) / 3.;
        let hit = detail.hit([q.x(), q.z()]).unwrap();
        let value = sheet.visible_height(hit, 0.);
        if q.y() > hit.ground.elevation {
            assert!((q.y() - value.unwrap()).abs() < 1e-5);
            visible += 1;
        } else {
            assert_eq!(value, None);
        }
    }
    assert!(visible > 0);
    assert_eq!(
        sheet.visible_height(detail.hit([0.4, 0.]).unwrap(), 0.),
        None
    );
}
