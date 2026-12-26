use super::*;

#[test]
fn far_mips_keep_gaps_in_a_dense_fan_but_not_in_its_support() {
    // Each 2x2 footprint contains one needle and three openings.
    // The same area-only alpha would pass or fail every pixel together.
    let src = Image::build(256, |x, y| {
        if (x | y) & 1 == 0 {
            [65, 127, 52, 255]
        } else {
            [0; 4]
        }
    });
    let base = [55, 102, 45, 88];
    let mut kept = 0;
    for i in 128 * 96..128 * 128 {
        let pixel = fan_cutout(&src, 128, i, base, 255);
        kept += usize::from(pixel[3] >= crate::texture::TWIG_ALPHA);
        if pixel[3] < crate::texture::TWIG_ALPHA {
            assert_eq!(pixel[..3], base[..3]);
        }
        let stem = fan_cutout(&src, 128, i, [105, 75, 52, 42], 0);
        assert!(stem[3] >= crate::texture::TWIG_ALPHA);
    }
    assert_eq!(kept, 128 * 32 / 4);
    assert_eq!(fan_cutout(&src, 256, 0, base, 255), base);
    assert_eq!(fan_cutout(&src, 32, 0, [0; 4], 0), [0; 4]);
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
