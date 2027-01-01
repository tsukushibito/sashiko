use super::*;
use sashiko_terrain::{BlockFinish, TerrainBlock, TerrainLayout};

#[test]
fn only_shaped_wood_requires_the_kit_and_scan() {
    let mut scene = TerrainLayout::default();
    let board = TerrainBlock {
        size: [0.32, 0.1, 3.6],
        top: [0.32, 3.6],
        base: [4., 0., 4.],
        tint: [128; 3],
        yaw: 0.,
        finish: BlockFinish::Timber,
    };
    scene.blocks.push(board);
    assert!(ground_maps(&scene).eq(GROUND_MAPS));
    scene.blocks.extend(
        [TerrainBlock {
            finish: BlockFinish::CrossPlank(2),
            ..board
        }; 2],
    );
    assert!(
        ground_maps(&scene).eq(GROUND_MAPS
            .into_iter()
            .chain(["woodgrain.rgba", timber::FILE]))
    );

    let mut bytes = [1024u32, 1024, 11]
        .map(u32::to_le_bytes)
        .as_flattened()
        .to_vec();
    bytes.resize(12 + 4 * ((1 << 22) - 1) / 3, 0);
    assert!(validate_map("woodgrain.rgba", &bytes).is_ok());
    bytes[8] = 10;
    assert!(validate_map("woodgrain.rgba", &bytes).is_err());
    bytes[8] = 11;
    bytes.pop();
    assert!(validate_map("woodgrain.rgba", &bytes).is_err());
}
