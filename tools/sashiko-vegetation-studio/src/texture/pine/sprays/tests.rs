use super::*;

#[test]
fn compression_uses_the_same_alpha_codes_in_bc3_and_the_fitting_pass() {
    let block = std::array::from_fn(|i| [36, 44, 40, (i * 17) as u8]);
    let mut bc3 = [0; 16];
    let mut bc4 = [0; 8];
    texpresso::Format::Bc3.compress_block_masked(block, 0xffff, Default::default(), &mut bc3);
    texpresso::Format::Bc4.compress_block_masked(
        block.map(|p| [p[3], 0, 0, 0]),
        0xffff,
        Default::default(),
        &mut bc4,
    );
    assert_eq!(&bc3[..8], &bc4);
}

#[test]
fn flat_tiles_retain_separate_twigs_and_never_borrow_coverage() {
    let side = 256;
    let pixels = Image::build(side, |x, y| {
        let alpha = match x / 32 {
            0 => 0,
            1 => 255,
            // Two translucent columns of needles with a clear gap.
            2 if matches!(x % 32, 4..=11 | 20..=27) && (4..28).contains(&(y % 32)) => 70,
            _ => 0,
        };
        [65, 127, 52, alpha]
    })
    .pixels;
    let sprays = Sprays::new(Atlas {
        side,
        pixels,
        strands: vec![0; side * side],
        detail: vec![[128; 4]; side * side],
        axes: vec![[128, 128, 128, 0]; side * side],
    });
    let [color, _, _] = sprays.levels();
    let (pixels, remainder) = color.as_chunks::<4>();
    assert!(remainder.is_empty());
    for (i, &pixel) in pixels[..side * side / 2].iter().enumerate() {
        assert_eq!(pixel, folded(sprays.maps.color.pixels[i]));
    }
    let mut offset = 0;
    let mut n = side;
    while n >= 4 {
        let cell = n / 8;
        if cell >= 4 {
            for row in 4..8 {
                let at = |tile: usize, x: usize, y: usize| {
                    pixels[offset + (row * cell + y) * n + tile * cell + x][3]
                };
                for y in 0..cell {
                    for x in 0..cell {
                        assert_eq!(at(0, x, y), 0);
                        assert_eq!(at(1, x, y), 255);
                        assert_eq!(at(3, x, y), 0);
                    }
                }
                if cell >= 8 {
                    let mut hits = 0;
                    for y in 0..cell {
                        assert_eq!(at(2, cell / 2, y), 0);
                        for x in 0..cell {
                            hits += usize::from(at(2, x, y) >= crate::texture::TWIG_ALPHA);
                        }
                    }
                    // The original 70/255 is below cutoff. Both bands
                    // should now be visible, covering 2 × 8 × 24 of 32².
                    assert_eq!(hits, cell * cell * 3 / 8);
                }
            }
        }
        offset += n * n;
        n /= 2;
    }
    assert_eq!(pixels.len(), offset);
}

#[test]
fn small_mips_keep_some_fans_after_bc3_even_when_each_individual_mean_fails() {
    let side = 128;
    let pixels = Image::build(side, |x, y| {
        let width = 1 + x / 16;
        let inside = x % 16 < width && y % 16 < 8;
        [56, 80, 34, if inside { 255 } else { 0 }]
    })
    .pixels;
    // At most 8 × 8 of 16 × 16 pixels are covered on any tile.
    let [color, _, _] = Sprays::new(Atlas {
        side,
        pixels,
        strands: vec![0; side * side],
        detail: vec![[128; 4]; side * side],
        axes: vec![[128, 128, 128, 0]; side * side],
    })
    .levels();
    for (n, offset) in [(8, color.len() - 4 * (64 + 16)), (4, color.len() - 4 * 16)] {
        let mut bc3 = vec![0; n * n];
        let mut rgba = vec![0; 4 * n * n];
        let fmt = texpresso::Format::Bc3;
        fmt.compress(
            &color[offset..offset + 4 * n * n],
            n,
            n,
            Default::default(),
            &mut bc3,
        );
        fmt.decompress(&bc3, n, n, &mut rgba);
        for band in rgba[2 * n * n..].chunks_exact(n * n) {
            let hits = band
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] >= crate::texture::TWIG_ALPHA)
                .count();
            assert!(hits > 0 && hits < n * n / 4, "side {n}: {hits} texels");
        }
    }
}

#[test]
fn stand_in_needles_change_only_opacity_not_shading_or_the_folded_fallback() {
    let side = 64;
    let make = |selected: bool| {
        Sprays::new(Atlas {
            side,
            pixels: vec![[55, 85, 40, 45]; side * side],
            strands: (0..side * side)
                .map(|i| if selected && i % 4 == 0 { 12 } else { 0 })
                .collect(),
            detail: vec![[81, 110, 173, 85]; side * side],
            axes: vec![[128, 0, 128, 255]; side * side],
        })
        .levels()
    };
    let [a, detail, axes] = make(false);
    let [b, guide_detail, guide_axes] = make(true);
    assert_eq!(detail, guide_detail);
    assert_eq!(axes, guide_axes);
    let half = side * side * 2;
    assert_eq!(a[..half], b[..half]);
    assert_ne!(a[half..2 * half], b[half..2 * half]);
    for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        assert_eq!(p[..3], q[..3]);
    }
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
        strands: vec![0; 256],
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
