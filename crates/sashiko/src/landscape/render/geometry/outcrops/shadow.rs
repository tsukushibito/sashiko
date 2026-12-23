//! Use the generator's chart order to keep each shadow range contiguous.
//! On a folded or split rock, nearby centroids can belong to opposite
//! sides of a joint. A 6 × 6 quad tile uses 49 vertices and 72 triangles.
use crate::terrain::RockMesh;

pub(super) fn tiles(mesh: &RockMesh) -> Option<Vec<u32>> {
    const TILE: usize = 6;
    let count = mesh.triangles.len();
    // One or two closed fragments, with six square charts per fragment.
    let side = [12, 24].into_iter().find_map(|stride| {
        let n = (count / stride).isqrt();
        (n >= TILE && n.is_multiple_of(TILE) && n * n * stride == count).then_some(n)
    })?;
    // An imported mesh can have the same face count and unrelated
    // connectivity. Fall back to the ordinary spatial partition in that
    // case. Only the shared prototype pays this cost at registration.
    let mut last = vec![usize::MAX; mesh.positions.len()];
    let mut labels = vec![0; count];
    let mut label = 0;
    for y in (0..count / (2 * side)).step_by(TILE) {
        for x in (0..side).step_by(TILE) {
            let mut vertices = 0;
            for row in y..y + TILE {
                let first = 2 * (side * row + x);
                let range = first..first + 2 * TILE;
                labels[range.clone()].fill(label as u32);
                for &index in mesh.triangles[range].as_flattened() {
                    let tag = &mut last[index as usize];
                    if *tag != label {
                        *tag = label;
                        vertices += 1;
                    }
                }
            }
            if vertices != (TILE + 1).pow(2) {
                return None;
            }
            label += 1;
        }
    }
    Some(labels)
}
