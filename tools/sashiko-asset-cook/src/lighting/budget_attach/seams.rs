use super::Drawing;
use glam::{Vec2, Vec3};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Side {
    vertices: [u32; 2],
    reversed: bool,
}

/// The runtime evaluates four bilinear taps at mip zero. Couple that value
/// along shared smooth edges before encoding the page (including BC6H).
pub(super) type Seam = [[Vec2; 2]; 2];

pub(super) fn collect(draw: &Drawing, size: [usize; 2], out: &mut Vec<Seam>) {
    let mut edges = BTreeMap::new();
    let position = |i: u32| {
        draw.vertices[i as usize]
            .position
            .map(|v| if v == 0. { 0 } else { v.to_bits() })
    };
    for tri in draw.indices.as_chunks::<3>().0 {
        for k in 0..3 {
            let mut vertices = [tri[k], tri[(k + 1) % 3]];
            let mut key = vertices.map(position);
            let reversed = key[0] > key[1];
            if reversed {
                key.swap(0, 1);
                vertices.swap(0, 1);
            }
            // Retain only manifold pairs. Three coincident sides need not share light.
            let (sides, count) = edges.entry(key).or_insert(([None; 2], 0usize));
            if *count < 2 {
                sides[*count] = Some(Side { vertices, reversed });
            }
            *count += 1;
        }
    }
    let extent = Vec2::new(size[0] as f32, size[1] as f32);
    let uv = |i: u32| {
        let bytes = &draw.coordinates[i as usize * 8..][..8];
        Vec2::new(
            f32::from_le_bytes(bytes[..4].try_into().unwrap()),
            f32::from_le_bytes(bytes[4..].try_into().unwrap()),
        ) * extent
    };
    for (sides, count) in edges.into_values() {
        let ([Some(a), Some(b)], 2) = (sides, count) else {
            continue;
        };
        if a.reversed == b.reversed || a.vertices == b.vertices {
            continue;
        }
        let continuous = (0..2).all(|i| {
            let normal = |s: Side| Vec3::from(draw.vertices[s.vertices[i] as usize].normal);
            normal(a).dot(normal(b)) > 0.9999
        });
        if continuous {
            let ab = [a.vertices.map(uv), b.vertices.map(uv)];
            if ab[0] != ab[1] {
                out.push(ab);
            }
        }
    }
}

fn taps(p: Vec2, [w, h]: [usize; 2]) -> [(usize, f32); 4] {
    let coord = p - 0.5;
    let lo = coord.floor();
    let f = coord - lo;
    std::array::from_fn(|i| {
        let x = i % 2;
        let y = i / 2;
        let col = (lo.x as isize + x as isize).clamp(0, w as isize - 1) as usize;
        let row = (lo.y as isize + y as isize).clamp(0, h as isize - 1) as usize;
        let weight = (if x == 0 { 1. - f.x } else { f.x }) * (if y == 0 { 1. - f.y } else { f.y });
        (row * w + col, weight)
    })
}

pub(super) fn reconcile(page: &mut [Vec3], size: [usize; 2], seams: &[Seam]) {
    for _ in 0..8 {
        for edge in seams {
            let span = edge.iter().map(|[a, b]| a.distance(*b)).fold(0., f32::max);
            let steps = (2. * span).ceil().max(1.) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let [a, b] = edge.map(|[lo, hi]| taps(lo.lerp(hi, t), size));
                let value =
                    |taps: &[(usize, f32); 4]| taps.iter().map(|&(i, w)| w * page[i]).sum::<Vec3>();
                // Project onto equality of the two filtered samples. Under-relax
                // because neighbouring edge samples use some of the same texels.
                let norm: f32 = a.iter().chain(&b).map(|&(_, w)| w * w).sum();
                let correction = (value(&b) - value(&a)) * (0.5 / norm);
                for (weights, sign) in [(a, 1.), (b, -1.)] {
                    for (i, w) in weights {
                        page[i] = (page[i] + sign * w * correction).max(Vec3::ZERO);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bilinear_edge_values_converge_without_changing_far_texels() {
        let size = [16, 8];
        let mut page: Vec<_> = (0..128)
            .map(|i| Vec3::splat(if i % 16 < 8 { 1. } else { 3. }))
            .collect();
        let edge = [
            [Vec2::new(3., 1.), Vec2::new(3., 7.)],
            [Vec2::new(12., 7.), Vec2::new(12., 1.)],
        ];
        reconcile(&mut page, size, &[edge]);
        let sample = |p| {
            taps(p, size)
                .into_iter()
                .map(|(i, w)| page[i] * w)
                .sum::<Vec3>()
        };
        // The initial edge jump is two units. Require at least a 99% reduction.
        assert!(sample(Vec2::new(3., 3.5)).abs_diff_eq(sample(Vec2::new(12., 4.5)), 0.02));
        assert_eq!(page[0], Vec3::ONE);
        assert_eq!(page[15], Vec3::splat(3.));
    }
}
