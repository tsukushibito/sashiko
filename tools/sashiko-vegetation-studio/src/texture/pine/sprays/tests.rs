use super::*;

#[test]
fn far_mips_retain_area_instead_of_selecting_one_needle_or_scaling_for_cutoff() {
    // A 2x2 cell with one opaque needle, one partial tip and two gaps.
    // Constant patches at the sides exercise both endpoints.
    let side = 128;
    let pixels = Image::build(side, |x, y| {
        let alpha = match x / 32 {
            0 => 0,
            3 => 255,
            _ => [255, 63, 0, 0][(x % 2) + 2 * (y % 2)],
        };
        [65, 127, 52, alpha]
    })
    .pixels;
    let sprays = Sprays::new(Atlas {
        side,
        pixels,
        detail: vec![[128; 4]; side * side],
        axes: vec![[0; 4]; side * side],
    });
    let [color, _, _] = sprays.levels();
    let (pixels, remainder) = color.as_chunks::<4>();
    assert!(remainder.is_empty());
    let start = side * side * 3 / 4;
    assert_eq!(
        &pixels[start..side * side],
        &sprays.maps.color.pixels[start..]
    );
    for (i, &pixel) in pixels[..start].iter().enumerate() {
        assert_eq!(pixel, cutout(sprays.maps.color.pixels[i], i, side));
    }
    let mut offset = side * side;
    for n in [64, 32, 16, 8, 4] {
        for i in n * n * 3 / 4..n * n {
            let expected = [0, 80, 80, 255][4 * (i % n) / n];
            assert_eq!(pixels[offset + i][3], expected, "side={n} pixel={i}");
        }
        offset += n * n;
    }
    assert_eq!(pixels.len(), offset);
}

#[test]
fn fan_density_matches_the_reference_without_hardening_soft_edges() {
    let mut samples = [0, 64, 128, 255];
    calibrate_fans(&mut samples);
    assert_eq!([samples[0], samples[3]], [0, 255]);
    assert!(64 < samples[1] && samples[1] < samples[2] && samples[2] < 255);
    assert!(samples.iter().sum::<u32>().abs_diff(510) <= 1);
}

#[test]
fn correction_changes_only_partial_coverage_in_the_expected_direction() {
    for a in [0, 255] {
        for i in [0, 128] {
            let p = [9, 80, 30, a];
            assert_eq!(cutout(p, i, 16), p);
        }
    }
    let p = [9, 80, 30, 84];
    assert!(cutout(p, 0, 16)[3] < p[3]);
    assert!(cutout(p, 128, 16)[3] > p[3]);
}

#[test]
fn gutters_carry_no_direction_and_crossed_needles_lose_coherence() {
    let axes = Image {
        side: 2,
        pixels: vec![[0, 128, 128, 255], [255, 128, 128, 255], [255; 4], [255; 4]],
    };
    let empty = [128, 128, 128, 0];
    assert_eq!(reduce(&axes, &[0; 4], empty).pixels, [empty]);
    assert_eq!(
        reduce(&axes, &[90, 0, 0, 0], empty).pixels,
        [[0, 128, 128, 255]]
    );
    assert_eq!(
        reduce(&axes, &[90, 90, 0, 0], empty).pixels,
        [[128, 128, 128, 255]]
    );
}

#[test]
fn gltf_uses_standard_channels_and_runtime_retains_the_fibre_vector() {
    let atlas = Atlas {
        side: 16,
        pixels: vec![[51, 97, 45, 255]; 256],
        detail: vec![[128, 128, 158, 89]; 256],
        axes: vec![[0, 128, 128, 255]; 256],
    };
    let sprays = Sprays::new(atlas);
    let [color, detail, axes] = sprays.levels();
    assert_eq!(sprays.maps.normal.at(0, 0), [128, 128, 255, 255]);
    assert_eq!(sprays.maps.orm.at(0, 0), [158, 173, 0, 255]);
    assert_eq!(color.len(), 4 * (256 + 64 + 16));
    assert_eq!(detail.len(), color.len());
    assert!(
        detail
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&t| t == [128, 128, 158, 89])
    );
    assert!(
        axes.as_chunks::<4>()
            .0
            .iter()
            .all(|&t| t == [0, 128, 128, 255])
    );
}
