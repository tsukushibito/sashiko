use super::{Island, LIMIT, PageOverflow};
use glam::{DVec2, dvec2};
use std::cmp::Reverse;

// The longest edge of a triangulated quad is often its diagonal. Align its
// chart with a boundary edge before reserving the filtering footprint.
fn orient(island: &mut Island) {
    if island.faces.len() < 2 {
        return;
    }
    let mut points: Vec<_> = island.faces.iter().flat_map(|(_, t)| *t).collect();
    points.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    let mut hull = Vec::<DVec2>::new();
    for reverse in [false, true] {
        let start = hull.len();
        for i in 0..points.len() {
            let p = points[if reverse { points.len() - 1 - i } else { i }];
            while hull.len() >= start + 2 {
                let b = hull[hull.len() - 1];
                let a = hull[hull.len() - 2];
                if (b - a).perp_dot(p - a) > 0. {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    let mut best = island.size[0] * island.size[1];
    let mut frame = None;
    for i in (0..hull.len()).step_by(hull.len().div_ceil(32).max(1)) {
        let u = (hull[(i + 1) % hull.len()] - hull[i]).normalize_or_zero();
        let mut lo = DVec2::splat(f64::INFINITY);
        let mut hi = -lo;
        for p in &hull {
            let q = dvec2(u.dot(*p), u.perp_dot(*p));
            lo = lo.min(q);
            hi = hi.max(q);
        }
        let span = hi - lo;
        // Keep the private one-texel minimum through this change of basis.
        if span.min_element() < 1. || span.max_element() > f64::from(LIMIT - 4) {
            continue;
        }
        let size = span.to_array().map(|v| v.ceil() as u32 + 4);
        let area = size[0] * size[1];
        if area < best {
            best = area;
            frame = Some((u, lo, size));
        }
    }
    if let Some((u, lo, size)) = frame {
        for (_, tri) in &mut island.faces {
            for p in tri {
                *p = dvec2(u.dot(*p), u.perp_dot(*p)) - lo;
            }
        }
        island.size = size;
    }
}

#[derive(Clone, Copy)]
enum IslandCut {
    Midpoint { axis: usize, at: f64 },
    StripDirection,
}

impl IslandCut {
    fn side(self, face: &[DVec2; 3]) -> usize {
        let [a, b, c] = *face;
        match self {
            Self::Midpoint { axis, at } => usize::from((a + b + c)[axis] >= 3. * at),
            Self::StripDirection => {
                let span = a.max(b).max(c) - a.min(b).min(c);
                usize::from(span.x > span.y)
            }
        }
    }
}

// Large L-shaped strips can enclose much more empty space than their faces.
// Cut only along mesh edges, and charge both child boxes for their gutters.
pub(super) fn split_sparse(islands: &mut Vec<Island>) {
    let mut i = 0;
    while i < islands.len() {
        let island = &islands[i];
        let [w, h] = island.size;
        let box_area = w * h;
        if island.faces.len() < 2 || box_area < 64 * 64 {
            i += 1;
            continue;
        }
        let area: f64 = island
            .faces
            .iter()
            .map(|(_, [a, b, c])| (*b - *a).perp_dot(*c - *a).abs() * 0.5)
            .sum();
        if 4. * area >= f64::from(box_area) {
            i += 1;
            continue;
        }
        let mut best = None;
        let mut cost = box_area / 2;
        for cut in [
            IslandCut::Midpoint {
                axis: 0,
                at: 0.5 * f64::from(w - 4),
            },
            IslandCut::Midpoint {
                axis: 1,
                at: 0.5 * f64::from(h - 4),
            },
            IslandCut::StripDirection,
        ] {
            let mut lo = [DVec2::splat(f64::INFINITY); 2];
            let mut hi = [DVec2::splat(f64::NEG_INFINITY); 2];
            for (_, face) in &island.faces {
                let side = cut.side(face);
                for &p in face {
                    lo[side] = lo[side].min(p);
                    hi[side] = hi[side].max(p);
                }
            }
            let spans = [hi[0] - lo[0], hi[1] - lo[1]];
            if spans.iter().any(|s| s.min_element() < 1.) {
                continue;
            }
            let sizes = spans.map(|s| s.to_array().map(|v| v.ceil() as u32 + 4));
            let sum = sizes.iter().map(|[w, h]| w * h).sum();
            if sum < cost {
                best = Some((cut, lo, sizes));
                cost = sum;
            }
        }
        if let Some((cut, lo, sizes)) = best {
            let mut children = sizes.map(|size| Island {
                level: island.level,
                size,
                minimum_applied: island.minimum_applied,
                faces: Vec::new(),
            });
            for (id, face) in islands[i].faces.drain(..) {
                let side = cut.side(&face);
                children[side].faces.push((id, face.map(|p| p - lo[side])));
            }
            let [first, second] = children;
            islands[i] = first;
            islands.push(second);
        } else {
            i += 1;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Placement {
    x: u32,
    y: u32,
    flipped: bool,
}

impl Placement {
    pub(super) fn map(self, point: DVec2, size: [u32; 2]) -> DVec2 {
        let p = point + DVec2::splat(1.5);
        let p = if self.flipped {
            DVec2::from(size.map(f64::from)) - p
        } else {
            p
        };
        dvec2(f64::from(self.x), f64::from(self.y)) + p
    }
}

// Conservative bottom/top silhouette in each one-texel column. Clip triangle
// edges to the column widened by the bilinear gutter on both sides. This
// leaves three texels between unrelated surfaces, including at diagonal seams.
fn silhouette(island: &Island) -> Vec<[u16; 2]> {
    let mut columns = vec![[u16::MAX, 0]; island.size[0] as usize];
    for (_, tri) in &island.faces {
        let min = tri[0].min(tri[1]).min(tri[2]);
        let max = tri[0].max(tri[1]).max(tri[2]);
        let start = min.x.floor() as usize;
        let end = ((max.x + 3.).ceil() as usize).min(columns.len());
        for (index, col) in columns[start..end].iter_mut().enumerate() {
            let left = (start + index) as f64 - 3.;
            let right = (start + index + 1) as f64;
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for edge in 0..3 {
                let a = tri[edge];
                let b = tri[(edge + 1) % 3];
                if a.x.min(b.x) > right || a.x.max(b.x) < left {
                    continue;
                }
                if a.x == b.x {
                    lo = lo.min(a.y.min(b.y));
                    hi = hi.max(a.y.max(b.y));
                } else {
                    for x in [left, right] {
                        let t = ((x - a.x) / (b.x - a.x)).clamp(0., 1.);
                        let y = a.y + (b.y - a.y) * t;
                        lo = lo.min(y);
                        hi = hi.max(y);
                    }
                }
            }
            if lo <= hi {
                col[0] = col[0].min(lo.floor() as u16);
                col[1] = col[1].max((hi + 3.).ceil() as u16);
            }
        }
    }
    columns
}

fn fit(
    islands: &[Island],
    shapes: &[Vec<[u16; 2]>],
    width: u32,
) -> Option<([u32; 2], Vec<Placement>)> {
    let mut skyline = vec![0u32; width as usize];
    let mut used = [0, 0];
    let mut placements = Vec::with_capacity(islands.len());
    for (island, shape) in islands.iter().zip(shapes) {
        let [w, h] = island.size;
        let end = width.checked_sub(w)?;
        let mut best = (u32::MAX, 0, false);
        let height_at = |x: u32, flipped: bool, stop: u32| {
            let mut y = 0;
            for (i, &[lo, hi]) in shape.iter().enumerate() {
                if lo <= hi {
                    let (column, bottom) = if flipped {
                        (shape.len() - 1 - i, h - u32::from(hi))
                    } else {
                        (i, u32::from(lo))
                    };
                    y = y.max(skyline[x as usize + column].saturating_sub(bottom));
                    if y > stop {
                        break;
                    }
                }
            }
            y
        };
        // Bound candidate search on large receivers with many small islands.
        // Refine the best coarse location down to a single texel.
        let stride = (end / 48).max(1) as usize;
        for x in (0..=end).step_by(stride).chain([end]) {
            for flipped in [false, true] {
                best = best.min((height_at(x, flipped, best.0), x, flipped));
            }
            if best.0 == 0 {
                break;
            }
        }
        if best.0 != 0 && stride > 1 {
            let x = best.1;
            for x in x.saturating_sub(stride as u32)..=(x + stride as u32).min(end) {
                for flipped in [false, true] {
                    best = best.min((height_at(x, flipped, best.0), x, flipped));
                }
            }
        }
        let (y, x, flipped) = best;
        if y + h > LIMIT {
            return None;
        }
        for (i, &[lo, hi]) in shape.iter().enumerate() {
            if lo <= hi {
                let (column, top) = if flipped {
                    (shape.len() - 1 - i, h - u32::from(lo))
                } else {
                    (i, u32::from(hi))
                };
                skyline[x as usize + column] = y + top;
            }
        }
        used[0] = used[0].max(x + w);
        used[1] = used[1].max(y + h);
        placements.push(Placement { x, y, flipped });
    }
    Some((used, placements))
}

pub(super) fn layout(islands: &mut [Island]) -> Result<([u32; 2], Vec<Placement>), PageOverflow> {
    for island in &mut *islands {
        orient(island);
        // Horizontal strips can stack without a tall skyline column blocking
        // later islands. Use a rigid quarter turn to preserve density.
        if island.size[1] > 4 * island.size[0] {
            let width = island
                .faces
                .iter()
                .flat_map(|(_, tri)| tri)
                .fold(0_f64, |v, p| v.max(p.x));
            for (_, tri) in &mut island.faces {
                for p in tri {
                    *p = dvec2(p.y, width - p.x);
                }
            }
            island.size.swap(0, 1);
        }
    }
    islands.sort_by_key(|i| (Reverse(i.size[1]), Reverse(i.size[0])));
    let shapes: Vec<_> = islands.iter().map(silhouette).collect();
    let area: u64 = shapes
        .iter()
        .flatten()
        .map(|[lo, hi]| u64::from(hi.saturating_sub(*lo)))
        .sum();
    let widest = islands.iter().map(|i| i.size[0]).max().unwrap_or(1);
    let width = widest.max((area as f64).sqrt().ceil() as u32).min(LIMIT);
    let mut best = fit(islands, &shapes, width);
    // A square is often a poor fit for rows of long or irregular islands.
    // Compare the actual occupied extents, including the same filter gutters.
    for alternative in [(width * 3 / 4).max(widest), (width * 3 / 2).min(LIMIT)] {
        if alternative != width
            && let Some(candidate) = fit(islands, &shapes, alternative)
            && best
                .as_ref()
                .is_none_or(|(size, _)| candidate.0[0] * candidate.0[1] < size[0] * size[1])
        {
            best = Some(candidate);
        }
    }
    best.or_else(|| {
        (width < LIMIT)
            .then(|| fit(islands, &shapes, LIMIT))
            .flatten()
    })
    .ok_or(PageOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::MeshBlob;

    #[test]
    fn narrow_arms_pack_without_reserving_the_empty_middle_of_a_bend() {
        let points = [
            dvec2(0., 0.),
            dvec2(4., 0.),
            dvec2(4., 96.),
            dvec2(0., 96.),
            dvec2(100., 96.),
            dvec2(100., 100.),
            dvec2(0., 100.),
        ];
        let triangles =
            [[0, 1, 2], [0, 2, 3], [3, 2, 6], [2, 4, 5], [2, 5, 6]].map(|t| t.map(|i| points[i]));
        let mut islands = vec![Island {
            level: 0,
            size: [104; 2],
            minimum_applied: false,
            faces: triangles.into_iter().enumerate().collect(),
        }];
        split_sparse(&mut islands);
        let (size, placements) = layout(&mut islands).unwrap();
        assert!(size[0] * size[1] < 104 * 104 / 3);
        let mut seen = [false; 5];
        for (island, at) in islands.iter().zip(placements) {
            for &(id, uv) in &island.faces {
                assert!(!std::mem::replace(&mut seen[id], true));
                let uv = uv.map(|p| at.map(p, island.size));
                for edge in 0..3 {
                    let next = (edge + 1) % 3;
                    assert!(
                        (uv[edge].distance(uv[next])
                            - triangles[id][edge].distance(triangles[id][next]))
                        .abs()
                            < 1e-8
                    );
                }
            }
        }
        assert!(seen.into_iter().all(|v| v));
    }

    #[test]
    fn a_t_junction_that_crosses_after_f32_storage_gets_its_own_gutter() {
        let end = dvec2(3.4, 7.2);
        let gap = dvec2(0., 1e-8);
        let faces = vec![
            (0, [DVec2::ZERO, end, dvec2(end.x, 0.)]),
            (1, [end * 0.67 + gap, end + gap, dvec2(2.55, 11.2)]),
        ];
        let source = MeshBlob {
            vertices: faces
                .iter()
                .flat_map(|(_, t)| {
                    t.map(|p| sashiko_asset::MeshVertex {
                        position: [p.x as f32, p.y as f32, 0.],
                        ..Default::default()
                    })
                })
                .collect(),
            indices: (0..6).collect(),
        };
        assert!(!super::super::super::overlaps(&faces[0].1, &faces[1].1));
        let mut islands = vec![Island {
            level: 0,
            faces,
            size: [8, 16],
            minimum_applied: false,
        }];
        let at = Placement {
            x: 1000,
            y: 1000,
            flipped: false,
        };
        assert!(
            !super::super::quantization::verify(&mut islands, &[at], [2046; 2], &source, None, 0.5)
                .unwrap()
        );
        assert_eq!(islands.len(), 2);
        assert!(islands.iter().all(|i| i.faces.len() == 1));
    }

    #[test]
    fn two_triangular_charts_share_the_bounding_rectangle_with_a_filter_gutter() {
        let tri = [DVec2::ZERO, dvec2(100., 0.), dvec2(0., 100.)];
        let mut islands = [0, 1].map(|id| Island {
            level: 0,
            faces: vec![(id, tri)],
            size: [104; 2],
            minimum_applied: false,
        });
        let (size, at) = layout(&mut islands).unwrap();
        assert!(size[0] * size[1] < 13_000);
        let [a, b] = [0, 1].map(|i| tri.map(|p| at[i].map(p, islands[i].size)));
        assert!(!super::super::super::overlaps(&a, &b));
        for (points, other) in [(a, b), (b, a)] {
            for p in points {
                for i in 0..3 {
                    let edge = other[(i + 1) % 3] - other[i];
                    let t = ((p - other[i]).dot(edge) / edge.length_squared()).clamp(0., 1.);
                    assert!(p.distance(other[i] + t * edge) >= 3.);
                }
            }
        }
    }
}
