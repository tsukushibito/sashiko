use super::*;
use crate::GridSpec;

fn grid() -> TerrainGrid {
    GridSpec {
        origin: [-4, -2],
        spacing_mm: 500,
        tile_cells: 4,
        tiles: [2, 2],
    }
    .try_into()
    .unwrap()
}

#[test]
fn invalid_windows_and_edges_never_become_visible() {
    let g = grid();
    let mut s = g.spec();
    s.tiles = [u16::MAX; 2];
    assert!(TerrainGrid::try_from(s).is_err());
    s.tiles = [2, 2];
    s.origin[0] = i32::MIN;
    assert!(TerrainGrid::try_from(s).is_err());
    assert!(TerrainSnapshot::from_fn(g, 0, |_| TerrainSample::soil(f32::NAN)).is_err());
    let snap = TerrainSnapshot::from_fn(g, 0, |_| TerrainSample::soil(4.)).unwrap();
    let mut tiles = snap.tiles().to_vec();
    tiles[1] = Arc::new(TerrainTile::sample(g, [1, 0], |_| TerrainSample::soil(4.001)).unwrap());
    assert!(TerrainSnapshot::from_tiles(g, 1, tiles).is_err());
    assert!(snap.height([f32::NAN, 0.]).is_none());
    assert!(snap.query([2.00001, 0.]).is_none());
    assert_eq!(snap.query([2., 3.]).unwrap().elevation, 4.);
}

#[test]
fn diagonal_matches_contact_faces_and_normals_cross_tile_boundaries() {
    let s =
        TerrainSnapshot::from_fn(grid(), 4, |[i, j]| TerrainSample::soil((i * j) as f32)).unwrap();
    assert_eq!(s.height([-1.75, -0.75]), Some(0.));
    assert_eq!(s.height([-1.625, -0.625]), Some(0.5));
    let v = s.query([0., 1.]).unwrap();
    assert_eq!(v.elevation, 16.);
    assert_eq!(v.normal, Vec3::new(-8., 1., -8.).normalize_or_zero());
    assert_eq!(v.curvature, 0.);
    for id in s.grid().tiles() {
        let mesh = s.mesh(id).unwrap();
        for p in mesh.vertices() {
            assert_eq!(Some(p.y()), s.height([p.x(), p.z()]));
        }
    }
}

#[test]
fn mesh_inputs_match_full_queries_across_diagonals_and_seams() {
    let s = TerrainSnapshot::from_fn(grid(), 0, |[x, z]| {
        let rock = (x * z) as u8;
        TerrainSample {
            material: [rock, 255 - rock, 0, 0],
            river_depth: 0.1 * x as f32,
            flow: [x as f32 * 0.021, z as f32 * -0.035],
            ..TerrainSample::soil(1.)
        }
    })
    .unwrap();
    for p in [[-0.43, 0.13], [-0.02, 0.3], [0., 1.], [2., 3.], [3., 0.]] {
        let q = s.query(p);
        assert_eq!(s.rock_weight(p), q.as_ref().map(|v| v.material[0]));
        assert_eq!(
            s.bed_and_depth(p),
            q.as_ref().map(|v| (v.elevation, v.river_depth))
        );
        assert_eq!(s.flow_at(p), q.map(|v| v.flow));
    }
}

#[test]
fn non_binary_far_grid_and_change_classes() {
    let g = TerrainGrid::try_from(GridSpec {
        origin: [100_000, -125_000],
        spacing_mm: 333,
        ..grid().spec()
    })
    .unwrap();
    let a = TerrainSnapshot::from_fn(g, 0, |[i, j]| TerrainSample::soil((i + j) as f32)).unwrap();
    let b = TerrainSnapshot::from_fn(g, 1, |p| {
        let mut s = a.vertex(p);
        if p == [3, 2] {
            s.elevation += 2.;
        }
        if p == [7, 7] {
            s.material = [255, 0, 0, 0];
        }
        s
    })
    .unwrap();
    assert_eq!(
        a.mesh([0, 0]).unwrap().vertices()[24],
        a.mesh([1, 1]).unwrap().vertices()[0]
    );
    for p in a.mesh([1, 1]).unwrap().vertices() {
        assert_eq!(Some(p.y()), a.height([p.x(), p.z()]));
    }
    let changes = TerrainChangeSet::between(&a, &b);
    assert_eq!(changes.samples, [[0, 0], [1, 1]]);
    assert_eq!(changes.collision, [[0, 0]]);
    assert_eq!(changes.drainage, changes.collision);
    assert_eq!(changes.shading, [[0, 0], [1, 0], [1, 1]]);
}

#[test]
fn shading_halo_matches_full_normals_for_interior_edges_and_corners() {
    for cells in [1, 2, 4] {
        let g = TerrainGrid::try_from(GridSpec {
            tile_cells: cells,
            tiles: [3, 3],
            ..grid().spec()
        })
        .unwrap();
        let a = TerrainSnapshot::from_fn(g, 0, |_| TerrainSample::soil(0.)).unwrap();
        let [width, depth] = g.dimensions();
        for z in 0..depth {
            for x in 0..width {
                let b = TerrainSnapshot::from_fn(g, 1, |p| {
                    TerrainSample::soil(if p == [x, z] { 1. } else { 0. })
                })
                .unwrap();
                let changes = TerrainChangeSet::between(&a, &b);
                let expected: Vec<_> = g
                    .tiles()
                    .filter(|&id| {
                        let [i, j] = g.tile_origin(id);
                        (j..=j + g.cells()).any(|v| {
                            (i..=i + g.cells()).any(|u| {
                                let p = [u, v];
                                a.vertex(p) != b.vertex(p) || a.normal(p) != b.normal(p)
                            })
                        })
                    })
                    .collect();
                assert_eq!(changes.shading, expected, "{cells} at {x},{z}");
            }
        }
    }
}
