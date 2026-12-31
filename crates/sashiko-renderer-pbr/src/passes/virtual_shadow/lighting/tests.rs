use super::*;

#[test]
fn fourth_matrix_selects_the_static_map_without_changing_the_clipmap() {
    let uv = [[1., 2., 3., 4.], [5., 6., 7., 8.]];
    let map = DistantSun::new(uv, 0.25).unwrap();
    let mut camera = [0xaa; crate::pbr::VIEW_BYTES];
    DistantSun::write_camera(&mut camera, Some(map));
    let values = camera[320..384].as_chunks::<4>().0;
    for (&word, &expected) in values.iter().zip(uv.as_flattened()) {
        assert_eq!(f32::from_le_bytes(word), expected);
    }
    assert_eq!(f32::from_le_bytes(values[15]), 0.25);
    DistantSun::write_camera(&mut camera, None);
    assert_eq!(camera[320..384], [0; 64]);
    assert!(
        camera[..320]
            .iter()
            .chain(&camera[384..])
            .all(|b| *b == 0xaa)
    );
}

#[test]
fn static_projection_requires_finite_rows_and_a_positive_world_bias() {
    let mut uv = [[1.; 4]; 2];
    for bad in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(DistantSun::new(uv, bad).is_err());
    }
    uv[1][3] = f32::NAN;
    assert!(DistantSun::new(uv, 0.25).is_err());
}
