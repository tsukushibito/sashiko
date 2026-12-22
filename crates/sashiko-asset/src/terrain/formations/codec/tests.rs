use super::*;
use sashiko_terrain::GridSpec;

#[test]
fn site_count_discriminant_and_finite_fields_are_checked_before_publication() {
    let grid = GridSpec {
        origin: [0; 2],
        spacing_mm: 500,
        tile_cells: 1,
        tiles: [1; 2],
    }
    .try_into()
    .unwrap();
    let mut bytes = vec![0; site_bytes(grid) as usize];
    for sample in bytes.as_chunks_mut::<SITE>().0 {
        sample[9..13].copy_from_slice(&1.5_f32.to_le_bytes());
    }
    let decoded = decode_sites(grid, &bytes).unwrap();
    assert_eq!(decoded[0].joint_spacing_m, 1.5);
    #[cfg(feature = "world-encode")]
    assert_eq!(encode_sites(&decoded), bytes);
    assert!(decode_sites(grid, &bytes[1..]).is_err());
    bytes[SITE] = 3;
    assert!(decode_sites(grid, &bytes).is_err());
    bytes[SITE] = 0;
    bytes[1..5].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(decode_sites(grid, &bytes).is_err());
}

#[test]
fn mesh_checks_declared_sizes_positions_and_indices() {
    let mut data = [3_u32, 1].map(u32::to_le_bytes).as_flattened().to_vec();
    for v in [0_f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
        data.extend(v.to_le_bytes());
    }
    for i in [0_u32, 1, 2] {
        data.extend(i.to_le_bytes());
    }
    let mesh = decode_mesh(&data).unwrap();
    assert_eq!(mesh.triangles, [[0, 1, 2]]);
    #[cfg(feature = "world-encode")]
    assert_eq!(encode_mesh(&mesh).unwrap(), data);
    for i in 0..data.len() {
        assert!(decode_mesh(&data[..i]).is_err());
    }
    data[52] = 3;
    assert!(decode_mesh(&data).is_err());
    data[52] = 2;
    data[8..12].copy_from_slice(&f32::INFINITY.to_le_bytes());
    assert!(decode_mesh(&data).is_err());
    data[0..4].fill(0xff);
    assert!(decode_mesh(&data).is_err());
}
