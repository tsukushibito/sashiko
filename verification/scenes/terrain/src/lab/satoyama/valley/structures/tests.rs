use super::*;
use BlockFinish::{CrossPlank, Fieldstone, ForkedPost, Log, SplitPlank};

fn rail_seats(blocks: &[TerrainBlock], count: usize, joints: usize) {
    let mut supports = 0;
    let mut joins = 0;
    for post in blocks.iter().filter(|b| matches!(b.finish, ForkedPost(_))) {
        supports += 1;
        let (s, c) = post.yaw.sin_cos();
        let mut ends = Vec::new();
        for rail in blocks
            .iter()
            .filter(|b| matches!(b.finish, Log(_)) && b.base[1] > post.base[1])
        {
            let x = rail.base[0] - post.base[0];
            let z = rail.base[2] - post.base[2];
            if (c * z - s * x).abs() > 0.001 {
                continue;
            }
            let centre = c * x + s * z;
            let half = rail.size[0] * 0.5;
            if centre.abs() > half + 0.01 {
                continue;
            }
            assert_eq!(post.yaw, rail.yaw);
            let seat = post.base[1] + post.size[1] * BlockFinish::FORK_SEAT;
            let width = post.size[0].min(post.size[2]);
            let diameter = BlockFinish::RAIL_RATIO * width;
            assert!((rail.base[1] + 0.5 * rail.size[1] - seat).abs() < 1e-5);
            assert!((diameter - rail.size[1]).abs() < 1e-5);
            assert_eq!(rail.size[1], rail.size[2]);
            ends.push(centre - half * centre.signum());
        }
        ends.sort_by(f32::total_cmp);
        match ends.as_slice() {
            [end] => assert!(end.abs() > 0.15),
            [a, b] => {
                assert!((*a + 0.003).abs() < 0.0001 && (*b - 0.003).abs() < 0.0001);
                joins += 1;
            }
            _ => panic!("unseated rail at {:?}", post.base),
        }
    }
    assert_eq!(supports, count);
    assert_eq!(joins, joints);
}

#[test]
fn village_bridge_mixes_forks_and_supports_the_centre_mark() {
    let mut blocks = vec![];
    Site {
        blocks: &mut blocks,
        base: [66., DECK, 0.],
        yaw: 0.,
    }
    .bridge();
    rail_seats(&blocks, 14, 10);
    let mut planks: Vec<_> = blocks
        .iter()
        .filter(|b| matches!(b.finish, CrossPlank(_)))
        .collect();
    planks.sort_by(|a, b| a.base[0].total_cmp(&b.base[0]));
    assert_eq!(planks.len(), 61);
    assert!(planks.windows(2).all(|p| p[0].finish != p[1].finish));
    for id in 16..28 {
        assert!(planks.iter().any(|b| b.finish == CrossPlank(id)));
    }
    let mut edge = 56.5;
    let mut bands = [0; 2];
    for board in &planks {
        let start = board.base[0] - board.size[0] * 0.5;
        assert!((start - edge).abs() < 1e-5);
        edge = board.base[0] + board.size[0] * 0.5;
        assert!((board.base[1] + board.size[1] - DECK).abs() < 1e-6);
        assert!(board.size[2] > 3.5);
    }
    assert!((edge - 75.5).abs() < 1e-5);
    assert!(planks.iter().any(|b| b.base[0] == 66. && b.size[0] > 0.3));
    let forks: Vec<_> = blocks
        .iter()
        .filter(|b| matches!(b.finish, ForkedPost(_)))
        .collect();
    assert_eq!(forks.len(), 14);
    for row in forks.as_chunks::<7>().0 {
        let mut ids: Vec<_> = row
            .iter()
            .map(|b| b.finish.timber_profile().unwrap())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 7);
    }
    for i in 0..7 {
        assert_ne!(forks[i].finish, forks[i + 7].finish);
    }
    let fork = forks[0];
    assert!((fork.base[1] + BlockFinish::FORK_SEAT * fork.size[1] - DECK - 0.75).abs() < 0.001);
    for b in &blocks {
        if matches!(b.finish, Log(_)) && b.size[0] > 2. && b.base[1] > DECK + 0.2 {
            bands[usize::from(b.base[2] > 0.)] += 1;
            assert!((b.base[1] + b.size[1] * 0.5 - DECK - 0.75).abs() < 0.001);
        }
        if b.finish == Fieldstone {
            assert!((b.base[0] - 66.).abs() > 3.6);
        }
    }
    assert_eq!(bands, [6; 2]);
}

#[test]
fn mountain_walk_uses_longitudinal_splits_and_one_rail() {
    let mut blocks = vec![];
    let [x, y, z] = climb::CROSSING;
    Site {
        blocks: &mut blocks,
        base: [x, y, z],
        yaw: -std::f32::consts::FRAC_PI_2,
    }
    .footbridge();
    rail_seats(&blocks, 7, 5);
    let planks: Vec<_> = blocks
        .iter()
        .filter(|b| matches!(b.finish, SplitPlank(_)))
        .collect();
    assert_eq!(planks.len(), 15);
    for p in &planks {
        let Some(id) = p.finish.timber_profile() else {
            unreachable!()
        };
        assert_eq!(p.size[2] > 10., (28..33).contains(&id));
    }
    for i in -100..=100 {
        for across in [-0.88, -0.42, 0., 0.32, 0.88] {
            assert!(planks.iter().any(|b| {
                (b.base[0] - x - across).abs() <= 0.5 * b.size[0] + 1e-5
                    && (b.base[2] - z - 0.1 * i as f32).abs() <= 0.5 * b.size[2] + 1e-5
                    && (b.base[1] + b.size[1] - y).abs() < 1e-5
                    && b.yaw.abs() < 1e-6
            }));
        }
    }
    assert!(
        blocks
            .iter()
            .all(|b| b.base[1] + b.size[1] < y + 0.1 || b.base[0] < x - 0.7)
    );
}

// Read the production kit so a remesh or a change of stations cannot
// leave a socket on the wrong side of a plank. All distances are metres.
#[test]
fn posts_seat_in_their_sills_with_clearance_above_the_deck() {
    use sashiko::asset::terrain::timber::Kit;
    let mut blocks = Vec::new();
    Site {
        blocks: &mut blocks,
        base: [66., DECK, 0.],
        yaw: 0.,
    }
    .bridge();
    Site {
        blocks: &mut blocks,
        base: climb::CROSSING,
        yaw: -std::f32::consts::FRAC_PI_2,
    }
    .footbridge();
    let data = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/crossing/timber.mesh"));
    let kit = Kit::read(data, &blocks).unwrap();
    let [vertices, indices] = kit.assembly_size();
    assert!(vertices <= 64_000 && indices <= 3 * 80_000);
    let mut n = 0;
    for post in &blocks {
        let ForkedPost(id) = post.finish else {
            continue;
        };
        n += 1;
        let (s, c) = post.yaw.sin_cos();
        let mut seats = 0;
        for sill in &blocks {
            let Log(id_sill @ 38..=46) = sill.finish else {
                continue;
            };
            let x = post.base[0] - sill.base[0];
            let z = post.base[2] - sill.base[2];
            let at = c * x + s * z;
            let [length, height, width] = sill.size;
            if (c * z - s * x).abs() > 0.001 || at.abs() > length * 0.5 {
                continue;
            }
            seats += 1;
            let heel = post.base[1] - sill.base[1];
            assert!(heel >= 0.0299 && (height - heel - 0.09).abs() < 1e-5);
            let fork = kit.profile(id).unwrap();
            let socket = kit.profile(id_sill).unwrap();
            assert!(fork.vertices().iter().all(|v| v.position[1] >= -1e-6));
            // All four corners of the tenon have a corresponding recess
            // in the same beam, with 1 mm at its bottom and 0.47 mm per side.
            let scale = post.size[0] / 0.228;
            for along in [-1., 1.] {
                for across in [-1., 1.] {
                    assert!(fork.vertices().iter().any(|v| {
                        let [x, y, z] = v.position;
                        (x * post.size[0] - along * 0.038 * scale).abs() < 1e-5
                            && (y - 0.004).abs() < 1e-5
                            && (z * post.size[2] - across * 0.030 * scale).abs() < 1e-5
                    }));
                    assert!(
                        socket.vertices().iter().any(|v| {
                            let [x, y, z] = v.position;
                            (x * length - at - along * (0.038 * scale + 0.00047)).abs() < 2e-5
                                && (y * height - heel + 0.001).abs() < 1e-5
                                && (z * width - across * (0.030 * scale + 0.00047)).abs() < 1e-5
                        }),
                        "unseated profile {id} at {at} on {id_sill}"
                    );
                }
            }
        }
        assert_eq!(seats, 1);
    }
    assert_eq!(n, 21);
    anchors(&blocks, &kit);
}

/// Check the actual pin heads including their rims. Nothing should point
/// into a plank joint, miss the outer girder or sit above open water.
fn anchors(blocks: &[TerrainBlock], kit: &sashiko::asset::terrain::timber::Kit) {
    let mut total = 0;
    for sill in blocks {
        let Log(id @ 38..=46) = sill.finish else {
            continue;
        };
        let (s, c) = sill.yaw.sin_cos();
        let mut stations = Vec::new();
        for v in kit.profile(id).unwrap().vertices() {
            let [a, h, b] = v.position;
            if v.uv1.unwrap()[1] != 2. || h < 0.85 {
                continue;
            }
            let along = a * sill.size[0];
            let across = b * sill.size[2];
            stations.push(along);
            let x = sill.base[0] + c * along - s * across;
            let z = sill.base[2] + s * along + c * across;
            let under = |block: &&TerrainBlock| {
                let dx = x - block.base[0];
                let dz = z - block.base[2];
                let (sin, cos) = block.yaw.sin_cos();
                (dx * cos + dz * sin).abs() < 0.5 * block.size[0]
                    && (dz * cos - dx * sin).abs() < 0.5 * block.size[2]
                    && block.base[1] < sill.base[1]
            };
            let mut boards = 0;
            let mut logs = 0;
            for block in blocks.iter().filter(under) {
                match block.finish {
                    CrossPlank(_) | SplitPlank(_) => boards += 1,
                    Log(14 | 15) => logs += 1,
                    _ => {}
                }
            }
            assert_eq!((boards, logs), (1, 1), "fastener {id} at {x}, {z}");
        }
        stations.sort_unstable_by(f32::total_cmp);
        stations.dedup_by(|a, b| (*a - *b).abs() < 0.04);
        assert!(!stations.is_empty());
        total += stations.len();
    }
    assert_eq!(total, 38);
}
