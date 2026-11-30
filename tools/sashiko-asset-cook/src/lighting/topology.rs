use std::collections::HashMap;

// Only traverse manifold edges with opposite winding.
pub(super) fn neighbours<K: Copy + Ord + std::hash::Hash>(
    triangles: &[[u32; 3]],
    key: impl Fn(u32) -> K,
) -> Vec<[Option<usize>; 3]> {
    let mut result = vec![[None; 3]; triangles.len()];
    let mut edges = HashMap::new();
    for (id, face) in triangles.iter().enumerate() {
        let pos = face.map(&key);
        for edge in 0..3 {
            let (a, b) = (pos[edge], pos[(edge + 1) % 3]);
            if a == b {
                continue;
            }
            let entry = edges
                .entry((a.min(b), a.max(b)))
                .or_insert((0, [(0, 0, false); 2]));
            if entry.0 < 2 {
                entry.1[entry.0] = (id, edge, a < b);
            }
            entry.0 += 1;
        }
    }
    for (count, [(a, i, forward), (b, j, other)]) in edges.into_values() {
        if count == 2 && forward != other {
            result[a][i] = Some(b);
            result[b][j] = Some(a);
        }
    }
    result
}
