use super::*;

#[test]
fn scaled_sector_preserves_the_world_frame_before_interpolation() {
    for n in [
        Vec3::Y,
        Vec3::X,
        Vec3::new(0.35, 0.4, -0.21),
        Vec3::new(0.001, 1., -0.02),
    ] {
        let n = n.normalize_or_zero();
        let (normal, t) = mesh::local_frame(n);
        let world = Vec3::new(normal.x() / METRES, normal.y(), normal.z() / METRES);
        let tangent = Vec3::new(t.x() * METRES, t.y(), t.z() * METRES);
        assert_eq!(world, n);
        assert_eq!(tangent, Buffer::tangent(n));
        assert!(tangent.dot(world).abs() < 1e-5);
    }
}

#[test]
fn one_uphill_corner_is_not_a_footprint() {
    let mut contacts = [None; 14];
    contacts[..6].copy_from_slice(&[
        Some(0.2),
        Some(-2.),
        Some(-1.),
        Some(-0.5),
        Some(-3.),
        Some(-1.2),
    ]);
    let shift = support_level(contacts);
    assert_eq!(shift, -1.2);
    assert_eq!(
        contacts
            .into_iter()
            .flatten()
            .filter(|d| *d >= shift)
            .count(),
        4
    );
    contacts[2..].fill(None);
    assert_eq!(support_level(contacts), -2.);
    assert_eq!(support_level([None; 14]), 0.);
}

#[test]
fn cluster_handoff_finishes_even_when_the_camera_stops_in_the_band() {
    let mut state = ClusterFade::initial(135.);
    state.advance(108.);
    for d in [111., 116., 110., 120.].into_iter().cycle().take(15) {
        state.advance(d);
    }
    assert_eq!(state.coverage, 255);
    state.advance(121.);
    for _ in 0..15 {
        state.advance(114.);
    }
    assert_eq!(state.coverage, 0);
    for _ in 0..4 {
        state.advance(90.);
    }
    let before = state.coverage;
    state.advance(121.);
    assert_eq!(state.coverage, before - STEP);
}

#[test]
fn long_distance_clusters_use_the_camera_but_complete_local_maps_do_not() {
    for side in [4, 6, 16, 64] {
        let layout = AtlasLayout::new([0, 0], side).unwrap();
        let d = ClusterFade::distance(layout, [side - 1; 2], Vec3::ZERO);
        assert_eq!(ClusterFade::initial(d).near, side <= WIDTH);
        assert!(ClusterFade::initial(ClusterFade::distance(layout, [0, 0], Vec3::ZERO)).near);
    }
}
