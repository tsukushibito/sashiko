use super::*;

#[test]
fn tilting_the_sun_moves_the_projection_but_moving_along_a_ray_does_not() {
    let sun = Vec3::new(-0.35, 0.75, 0.4).normalize_or_zero();
    let bounds = [[-512., -512.], [512., 512.]];
    let map = Projection::new(bounds, sun).unwrap();
    let receiver = Vec3::new(-247.74, 4., 405.68);
    let [x, y] = map.pixel(receiver.to_array());
    let [u, v] = map.pixel((receiver + sun * 18.).to_array());
    assert!((x - u).abs().max((y - v).abs()) < 0.001);
    assert!(same_direction(sun, sun));
    assert!(!same_direction(sun, Vec3::Y));
    assert!(Projection::new(bounds, Vec3::X).is_none());
    for [x, z] in bounds {
        for h in [-32., 112.] {
            assert!(
                map.pixel([x, h, z])
                    .iter()
                    .all(|&p| (0.0..SIDE as f32).contains(&p))
            );
        }
    }
}

#[test]
fn heights_preserve_canopy_gaps_behind_clipped_faces_in_both_windings() {
    let mut map = Map {
        projection: Projection::new([[1.; 2], [SIDE as f32 - 1.; 2]], Vec3::Y).unwrap(),
        // Occupy just the first row of packed texels in this fixture.
        heights: vec![f16::MIN.to_le_bytes(); 2 * SIDE],
    };
    let face = |h| [[-2., h, -2.], [6., h, 2.], [-2., h, 2.]];
    map.triangle(face(6.), |x, y, _| x == y);
    let [a, b, c] = face(-3.);
    map.triangle([b, a, c], |_, _, _| true);
    map.triangle([a, b, b], |_, _, _| true);
    let read = |i| f16::from_le_bytes(map.heights[i]).to_f32();
    assert_eq!([read(0), read(1), read(2), read(3)], [6., -3., -3., 6.]);
    assert_eq!(read(address(3, 1)), -3.);
    assert_eq!(read(address(6, 0)), f16::MIN.to_f32());
    assert_eq!(address(SIDE - 1, SIDE - 1), SIDE * SIDE - 1);
}
