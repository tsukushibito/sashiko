use super::*;

fn tile(key: [usize; 2]) -> io::Result<Tile> {
    let mut decoder = Decoder {
        width: 0,
        input: vec![0; PACKED].into_boxed_slice(),
        grid: AtlasLayout::new([-2, -1], 4).unwrap(),
    };
    for (i, p) in decoder
        .input
        .as_chunks_mut::<STRIDE>()
        .0
        .iter_mut()
        .enumerate()
    {
        let x = key[0] * N + (i % W);
        let z = (3 - key[1]) * N + i / W;
        for (k, v) in p.iter_mut().enumerate() {
            *v = ((11 * x + 37 * z) * 23 * (k + 1)) as u8;
        }
    }
    let mut tile = Tile::new(layout(4));
    tile.key = key;
    decoder.unpack(&mut tile)?;
    Ok(tile)
}

#[test]
fn both_filtered_masks_share_full_borders_and_the_chart_has_opposite_z() -> io::Result<()> {
    let l = layout(4);
    let a = tile([1, 1])?;
    let b = tile([2, 1])?;
    let c = tile([1, 2])?;
    for ((a, b), c) in a.masks(l).into_iter().zip(b.masks(l)).zip(c.masks(l)) {
        for y in 0..PITCH {
            let at = y * 4 * PITCH;
            let end = at + 4 * PITCH;
            assert_eq!(&a[end - 8..end], &b[at..at + 8]);
        }
        let end = a.len();
        assert_eq!(&a[end - 8 * PITCH..], &c[..8 * PITCH]);
    }
    let row = 16 * (N + 1);
    for j in 0..=N {
        let end = (j + 1) * row;
        assert_eq!(
            &a.chart(l)[end - 16..end],
            &b.chart(l)[j * row..j * row + 16]
        );
    }
    assert_eq!(&a.chart(l)[..row], &c.chart(l)[N * row..]);
    let l = layout(64);
    assert!(l.max_bytes() <= super::super::TRANSFER);
    assert!(l.chart_size().iter().all(|&n| n <= 16384));
    Ok(())
}
