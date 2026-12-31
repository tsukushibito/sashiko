use super::*;

#[test]
fn cutouts_survive_downsampling_without_polluting_adjacent_stone_or_bark() {
    let [color, surface] = atlas();
    let mut start = 0;
    for mip in 0..LEVELS {
        let n = TILE >> mip;
        let stride = SIDE >> mip;
        for tile in 0..64 {
            let mut visible = 0;
            let mut coverage = 0;
            let mut roughness = [255, 0];
            let mut tilted = false;
            for y in 0..n {
                for x in 0..n {
                    let i = start + ((tile / 8 * n + y) * stride + tile % 8 * n + x) * 4;
                    let a = color[i + 3];
                    coverage += usize::from(a);
                    if a >= 128 {
                        visible += 1;
                        let texel = &surface[i..i + 4];
                        let len: f32 = texel[..3]
                            .iter()
                            .map(|&c| (f32::from(c) / 127.5 - 1.).powi(2))
                            .sum();
                        assert!((len - 1.).abs() < 0.016);
                        assert!(texel[2] >= 128);
                        tilted |= texel[0].abs_diff(128) > 3 || texel[1].abs_diff(128) > 3;
                        roughness[0] = roughness[0].min(texel[3]);
                        roughness[1] = roughness[1].max(texel[3]);
                    }
                }
            }
            if (16..48).contains(&tile) {
                assert!((n * n * 3..n * n * 191).contains(&coverage));
                // The last 4x4 mip integrates part of the silhouette into
                // its border. Smaller footprints see only the clear gutter.
                let corner = color[start + (tile / 8 * n * stride + tile % 8 * n) * 4 + 3];
                assert!(if n == 4 { corner < 128 } else { corner == 0 });
                if tile < 44 {
                    assert!(visible > 0, "lost tile {tile} at mip {mip}");
                }
            } else {
                assert_eq!(coverage, n * n * 255);
            }
            if mip == 0 {
                assert!(tilted && roughness[1] > roughness[0] + 5);
            }
        }
        start += stride * stride * 4;
    }
    assert_eq!(color.len(), start);
    assert_eq!(surface.len(), start);
}
