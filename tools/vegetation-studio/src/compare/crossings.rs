use sashiko_vegetation::{TreeSkeleton, Vec3};
use std::collections::HashMap;

/// Contacts between disjoint axes, approximating internodes as capsules.
/// Exclude adjacent segments, siblings, and the next segment near a fork.
pub(super) fn count(tree: &TreeSkeleton) -> usize {
    let mut bins = HashMap::<[i32; 3], Vec<usize>>::new();
    let mut stamp = vec![0; tree.segments().len()];
    let mut total = 0;
    for (i, s) in tree.segments().iter().enumerate() {
        let a = tree.start(s);
        let b = s.tip;
        let cells = |axis: usize| {
            let lo = (a[axis].min(b[axis]) - s.radius).floor() as i32;
            let hi = (a[axis].max(b[axis]) + s.radius).floor() as i32;
            lo..=hi
        };
        for x in cells(0) {
            for y in cells(1) {
                for z in cells(2) {
                    let bin = bins.entry([x, y, z]).or_default();
                    for &j in bin.iter() {
                        if stamp[j] == i {
                            continue;
                        }
                        stamp[j] = i;
                        let q = &tree.segments()[j];
                        if s.parent == Some(j) || s.parent == q.parent {
                            continue;
                        }
                        if let Some(p) = s.parent {
                            let g = tree.segments()[p].parent;
                            if g == Some(j) || g == q.parent {
                                continue;
                            }
                        }
                        if distance_squared(a, b, tree.start(q), q.tip)
                            < (s.radius + q.radius).powi(2)
                        {
                            total += 1;
                        }
                    }
                    bin.push(i);
                }
            }
        }
    }
    total
}

fn distance_squared(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f32 {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, uv, vv, uw, vw) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let det = uu * vv - uv * uv;
    let s = if det > 1e-6 * uu * vv {
        ((uv * vw - vv * uw) / det).clamp(0., 1.)
    } else {
        0.
    };
    let t = ((uv * s + vw) / vv).clamp(0., 1.);
    let s = ((uv * t - uw) / uu).clamp(0., 1.);
    (a + u * s).distance_squared(c + v * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crossing_parallel_and_disjoint_segments() {
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        assert_eq!(distance_squared(-x, x, -y, y), 0.);
        assert_eq!(distance_squared(-x, x, -x + z, x + z), 1.);
        assert_eq!(distance_squared(-x, x, y, y * 2.), 1.);
    }
}
