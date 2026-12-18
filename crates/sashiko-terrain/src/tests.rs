use super::*;
#[test]
fn morph_preserves_shared_boundary_and_matches_parent_diagonal() {
    let grid = HeightGrid::sample(Vec3::ZERO, 50, 1., |x, z| x * z + x * x + z * z).unwrap();
    let points = grid.vertices();
    let parent: Vec<_> = grid.morph_vertices().map(|(_, h)| h).collect();
    for i in [0, 1, 50, 51, 101, 51 * 50 + 5] {
        assert_eq!(parent[i], points[i].y());
    }
    assert_eq!(parent[52], (points[2].y() + points[102].y()) * 0.5);
    assert_eq!(parent[104], points[104].y());
}

#[test]
fn adjacent_grids_share_positions_normals_and_the_edit_stencil() {
    let h = |x: f32, z: f32| x * z;
    let left = HeightGrid::sample(-Vec3::X * 4., 4, 1., h).unwrap();
    let right = HeightGrid::sample(Vec3::ZERO, 2, 2., h).unwrap();
    for k in 0..=2 {
        let a = left.vertices()[4 + 10 * k];
        let b = right.vertices()[3 * k];
        assert_eq!(a, b);
        assert_eq!(surface_normal(a, 1., h), Vec3::new(-2. * b.z(), 2., 0.));
    }
    let changed = TerrainEdits::from_samples(vec![([1, 1], 30)]).unwrap();
    assert!(changed.changed_in_patch(&TerrainEdits::default(), [-4, 0], 4));
    assert!(!changed.changed_in_patch(&TerrainEdits::default(), [-5, 0], 4));
}

#[test]
fn interpolation_matches_collision_triangles_in_both_halves() {
    let height = |[x, z]: [i16; 2]| f32::from(x) * f32::from(z);
    let edits = TerrainEdits::default();
    assert_eq!(edits.height([0.25, 0.25], height), 0.);
    assert_eq!(edits.height([0.75, 0.75], height), 0.5);
    assert_eq!(edits.height([-0.25, -0.25], height), 0.);
    assert!(HeightGrid::sample(Vec3::ZERO, 0, 1., |_, _| 0.).is_err());
    assert!(HeightGrid::sample(Vec3::ZERO, 1, 0., |_, _| 0.).is_err());
}

#[test]
fn fallback_extends_only_the_render_mesh_and_never_overshoots() {
    let grid = HeightGrid::sample(Vec3::ZERO, 3, 2., |x, z| x * z).unwrap();
    assert!(grid.morph_vertices().all(|(p, y)| p.y() == y));
    let (positions, indices) = grid.skirted_mesh(2., |p| p).unwrap();
    assert_eq!(positions.len(), 16 + 24);
    assert_eq!(indices.len(), 54 + 72);
    assert_eq!(positions[16], positions[0] - Vec3::Y * 2.);
    assert_eq!(&indices[..54], grid.triangles().as_flattened());
    assert!(indices.iter().all(|&i| (i as usize) < positions.len()));
    assert!(grid.skirted_mesh(f32::NAN, |p| p).is_err());
    let mut transition = LodTransition::PARENT;
    assert_eq!(transition.weight(), 255);
    for _ in 0..14 {
        transition.advance(17);
    }
    assert_eq!(transition.weight(), 17);
    transition.advance(20);
    assert!(transition.settled());
}
