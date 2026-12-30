use super::*;

#[test]
fn bounded_tracks_reject_bad_sites_and_degenerate_segments() {
    let grid = TerrainGrid::try_from(crate::GridSpec {
        origin: [0; 2],
        spacing_mm: 1000,
        tile_cells: 32,
        tiles: [4; 2],
    })
    .unwrap();
    let scene = |path, radius| TerrainLayout {
        tracks: BTreeMap::from([(
            "ridge".to_owned(),
            GroundTrack {
                path,
                radius,
                cart: true,
            },
        )]),
        ..Default::default()
    };
    let path = vec![[4., 5.], [12., 5.], [12., 17.]];
    let valid = scene(path.clone(), 1.85);
    assert!(valid.validate(grid).is_ok());
    let lane = &valid.tracks["ridge"];
    assert_eq!(lane.distance_squared([8., 7.]), 4.);
    assert_eq!(lane.distance_squared([15., 21.]), 25.);
    assert_eq!(lane.distance_squared([4., 5.]), 0.);
    assert!(scene(path, f32::NAN).validate(grid).is_err());
    for path in [
        vec![],
        vec![[4., 5.]],
        vec![[0., 0.], [0., 0.]],
        vec![[0., 0.], [-1., 1.]],
        vec![[0., 1.], [f32::NAN, 0.]],
        [[0., 0.], [125., 125.]].repeat(32),
        [[0., 0.], [0.5, 0.]].repeat(4097),
    ] {
        assert!(scene(path, 1.).validate(grid).is_err());
    }
}
