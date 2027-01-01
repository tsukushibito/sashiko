use super::*;

const BLOCK: TerrainBlock = TerrainBlock {
    base: [0.; 3],
    size: [1.; 3],
    top: [1.; 2],
    yaw: 0.,
    tint: [96, 88, 77],
    finish: BlockFinish::Plain,
};

fn stub(rgb: [u8; 4]) -> Texture {
    Texture {
        desc: ImageDesc::rgba8(1024, 1024),
        data: rgb.repeat(1024 * 1024),
    }
}

#[test]
fn a_mixed_valley_fits_the_wood_and_stone_budget() {
    use BlockFinish::*;
    let mut blocks = Vec::new();
    for (count, finish) in [
        (230, Plain),
        (8, Timber),
        (114, Fieldstone),
        (27, Log(0)),
        (21, ForkedPost(0)),
        (61, CrossPlank(0)),
        (15, SplitPlank(0)),
    ] {
        blocks.extend(std::iter::repeat_n(TerrainBlock { finish, ..BLOCK }, count));
    }
    let girder = TerrainBlock {
        size: [18.65, 0.38, 0.38],
        finish: Log(14),
        ..BLOCK
    };
    blocks.extend([girder; 8]);
    let layout = Layout::new(&blocks);
    assert_eq!(layout.shelves[class(&girder)].width, 1024);
    let class = |finish| class(&TerrainBlock { finish, ..BLOCK });
    assert_eq!(layout.shelves[class(CrossPlank(0))].width, 680);
    assert_eq!(layout.shelves[class(ForkedPost(0))].height, 176);
    assert_eq!(layout.shelves[class(Log(0))].width, 584);
    assert!(
        descs(&blocks)
            .iter()
            .map(|d| d.byte_len().unwrap())
            .sum::<u64>()
            <= 64 << 20
    );
    assert!(layout.height <= 4096);
}

#[test]
fn binding_texels_are_denser_but_keep_the_pole_endpoints() {
    assert!(pole_u(0.).abs() < 1e-6 && (pole_u(1.) - 1.).abs() < 1e-6);
    assert!(pole_u(0.04) > 0.072);
    let mut previous = 0.;
    for i in 1..=100 {
        let u = i as f32 / 100.;
        let next = pole_u(u);
        assert!(next > previous);
        assert!((next + pole_u(1. - u) - 1.).abs() < 1e-6);
        previous = next;
    }
}

#[test]
fn a_girder_heavy_scene_includes_the_last_partial_row_of_every_shelf() {
    use BlockFinish::*;
    let girder = TerrainBlock {
        finish: Log(14),
        size: [18.65, 0.38, 0.38],
        top: [18.65, 0.38],
        ..BLOCK
    };
    // Every other class occupies one row, with the remaining 505
    // girders requiring 64 rows even though only one fills the last.
    let mut blocks = vec![girder; TerrainBlock::LIMIT];
    for (b, finish) in blocks.iter_mut().zip([
        Plain,
        Timber,
        Fieldstone,
        Log(8),
        CrossPlank(16),
        ForkedPost(0),
        SplitPlank(28),
    ]) {
        *b = TerrainBlock { finish, ..BLOCK };
    }
    let layout = Layout::new(&blocks);
    assert!(layout.height <= 4096, "atlas needs {} rows", layout.height);
}

#[test]
fn atlas_limits_include_mixed_shelves_and_extreme_profile_counts() {
    use BlockFinish::*;
    for kind in [
        Plain,
        Timber,
        Masonry,
        Log(0),
        SplitPlank(0),
        Fieldstone,
        ForkedPost(0),
    ] {
        for n in [1, 32, 33, 124, 125, 255, 506, 511, 512] {
            let mut blocks = vec![
                TerrainBlock {
                    finish: kind,
                    ..BLOCK
                };
                n
            ];
            for (i, other) in [
                Timber,
                Fieldstone,
                CrossPlank(0),
                Log(0),
                Plain,
                ForkedPost(0),
            ]
            .into_iter()
            .enumerate()
            {
                if i + 1 < n {
                    blocks[i].finish = other;
                }
            }
            for _ in 0..2 {
                let layout = Layout::new(&blocks);
                assert!(layout.width <= 4096 && layout.height <= 4096);
                if layout.height > 0 {
                    let mut last = [0; CLASSES];
                    for (b, rect) in blocks.iter().zip(layout.regions(&blocks)) {
                        let c = class(b);
                        let start = rect.y * layout.width + rect.x;
                        assert!(start >= last[c]);
                        last[c] = start + rect.width;
                        assert!(rect.x + rect.width <= layout.width);
                        assert_eq!(rect.y % 8, 0);
                        assert!(rect.y >= layout.shelves[c].y);
                        assert!(
                            rect.y + rect.height
                                <= layout.shelves.get(c + 1).map_or(layout.height, |s| s.y)
                        );
                    }
                }
                blocks.fill(TerrainBlock {
                    finish: kind,
                    ..BLOCK
                });
            }
        }
    }
}

#[test]
fn atlas_carries_a_grain_normal_and_a_flat_colour_only_fallback() {
    let stone = stub([127; 4]);
    let [colour, normal] = texels(&[BLOCK], None, None, &stone);
    assert_eq!(colour, [30, 25, 19, 0]);
    assert_eq!(normal, [128, 128, 255, 222]);
    let mixed = [
        BLOCK,
        TerrainBlock {
            finish: BlockFinish::Timber,
            ..BLOCK
        },
        BLOCK,
    ];
    let [c, n] = texels(&mixed, None, None, &stone);
    let [rgb, map] = descs(&mixed);
    assert_eq!(rgb.format, ImageDesc::rgba8(1, 1).format);
    assert_eq!(rgb.byte_len(), Some(c.len() as u64));
    assert_eq!(map.byte_len(), Some(n.len() as u64));
    assert!(n.as_chunks::<4>().0.iter().any(|p| p[1].abs_diff(128) > 15));
    for (slot, cut) in cuts(&mixed).enumerate() {
        for [u, v] in cut.face {
            assert!(u > 0. && v > 0. && u < 1. && v < 1.);
            if slot == 1 {
                continue;
            }
            let at = ((v * rgb.height as f32) as u32 * rgb.width + (u * rgb.width as f32) as u32)
                as usize;
            assert_eq!(c[4 * at..4 * at + 3], colour[..3]);
        }
    }
}

#[test]
fn contact_follows_the_sill_across_both_tread_directions_and_stops_at_the_foot() {
    let wood = stub([99, 128, 128, 130]);
    let sill = TerrainBlock {
        base: [0., 0.11, 1.6],
        size: [6., 0.13, 0.20],
        finish: BlockFinish::Log(38),
        ..BLOCK
    };
    let post = TerrainBlock {
        base: [1.5, 0.15, 1.6],
        size: [0.22, 1., 0.22],
        finish: BlockFinish::ForkedPost(0),
        ..BLOCK
    };
    let transverse = TerrainBlock {
        size: [0.3, 0.11, 3.6],
        finish: BlockFinish::CrossPlank(21),
        ..BLOCK
    };
    let lengthwise = TerrainBlock {
        yaw: std::f32::consts::FRAC_PI_2,
        base: [0., 0., 1.6],
        size: [0.44, 0.11, 6.],
        finish: BlockFinish::SplitPlank(28),
        ..BLOCK
    };
    for (member, other, hit, clear) in [
        (transverse, sill, [0.5 + 1.6 / 3.6, 0.5], [0.5, 0.5]),
        (lengthwise, sill, [0.5, 0.5], [0.5, 0.97]),
        (sill, post, [0.75, 0.5], [0.5, 0.5]),
    ] {
        let blocks = [member, other];
        let rect = Layout::new(&blocks).regions(&blocks).next().unwrap();
        let sample = |scene: &[TerrainBlock], [u, v]: [f32; 2]| {
            fibres::Board::new(&member, rect, &wood, None, scene)
                .sample(
                    GUTTER + (u * (rect.width - 2 * GUTTER) as f32) as u32,
                    GUTTER + (v * (rect.height - 2 * GUTTER) as f32) as u32,
                )
                .ao
        };
        assert!(sample(&blocks, hit) < sample(&[], hit));
        assert_eq!(sample(&blocks, clear), sample(&[], clear));
    }
}

#[test]
fn deck_boards_take_water_without_polishing_parallel_stripes() {
    let wood = stub([99, 129, 114, 130]);
    let stone = stub([127; 4]);
    let board = TerrainBlock {
        size: [0.3, 0.107, 3.6],
        top: [0.3, 3.6],
        finish: BlockFinish::CrossPlank(0),
        ..BLOCK
    };
    let mixed = [
        board,
        TerrainBlock {
            finish: BlockFinish::SplitPlank(0),
            ..board
        },
        BLOCK,
    ];
    let [c, n] = texels(&mixed, Some(&wood), None, &stone);
    let [rgb, map] = descs(&mixed);
    assert_eq!(rgb.byte_len(), Some(c.len() as u64));
    assert_eq!(map.byte_len(), Some(n.len() as u64));
    let sample = |i: usize, z: f32| {
        let [u, v] = cuts(&mixed).nth(i).unwrap().face[0];
        let uv = cuts(&mixed).nth(i).unwrap().face[2];
        let [u, v] = [u + (uv[0] - u) * (0.5 + z / 3.6), (v + uv[1]) * 0.5];
        let at = |desc: ImageDesc| {
            4 * ((v * desc.height as f32) as u32 * desc.width + (u * desc.width as f32) as u32)
                as usize
        };
        (c[at(rgb) + 3], n[at(map) + 3])
    };
    for z in [-0.815, 0.815] {
        assert!(sample(0, z).0 > 200);
        assert!(sample(0, z).1 > 154);
    }
    // Compare on the same sample grid so different atlas resolutions
    // cannot mask changes to grain, water response or roughness.
    let r = Layout::new(&mixed).regions(&mixed).next().unwrap();
    let grain = |block: &TerrainBlock| fibres::Board::new(block, r, &wood, None, &mixed);
    let (a, b) = (grain(&mixed[0]), grain(&mixed[1]));
    for y in GUTTER..r.height - GUTTER {
        for x in (GUTTER..r.width - GUTTER).step_by(5) {
            let p = a.sample(x, y);
            let q = b.sample(x, y);
            assert_eq!(
                (p.film, p.rough, p.rgb, p.ao, p.slope),
                (q.film, q.rough, q.rgb, q.ao, q.slope)
            );
        }
    }
    assert_eq!(sample(2, 0.).0, 0);
}
