//! Quantize projected branch shapes, then bake actual representatives.
//! Both the target and its representative use the same frame as the mesh.
use super::{CrownShoot, Frame, Model, Tips};

const DIMENSIONS: usize = 19;
type Shape = [f32; DIMENSIONS];

fn shape(frame: &Frame, model: &Model, tips: Tips<'_>, shoots: &[CrownShoot]) -> Shape {
    let mut shape = [0.; DIMENSIONS];
    // Splat the supporting shoot and bud separately. The distribution is
    // signed in card space: a fork leaning left should not get a right fork.
    let area: f32 = shoots.iter().map(|shoot| shoot.up[3]).sum();
    for (&(id, pose), shoot) in tips.iter().zip(shoots) {
        let bud = pose.point(model.shoots[id].bud);
        for (p, weight) in [(pose.base, 0.35), (bud, 0.65)] {
            let d = p - frame.origin;
            let x = (1.5 + 1.5 * d.dot(frame.right) / frame.radius).clamp(0., 3.);
            let y = (3. * d.dot(frame.axis) / frame.length).clamp(0., 3.);
            let i = (x as usize).min(2);
            let j = (y as usize).min(2);
            let u = x - i as f32;
            let v = y - j as f32;
            let w = weight * shoot.up[3] / area;
            for (at, f) in [(0, 1. - v), (4, v)] {
                shape[j * 4 + i + at] += w * f * (1. - u);
                shape[j * 4 + i + at + 1] += w * f * u;
            }
        }
    }
    // Log ratios compare relative scale and projected needle area. A
    // twofold mismatch costs about as much as relocating a quarter of a fork.
    let width = 2. * frame.radius;
    shape[16] = 0.25 * (width / frame.length).log2();
    shape[17] = 0.25 * (area / (width * frame.length)).log2();
    shape[18] = 0.15 * frame.length.log2();
    shape
}

fn distance(a: &Shape, b: &Shape) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum()
}

fn nearest(target: &Shape, centers: &[Shape]) -> usize {
    centers
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| distance(target, a).total_cmp(&distance(target, b)))
        .unwrap()
        .0
}

// Lloyd iterations from evenly spaced seeds in growth order. Snap each
// centre to a member of its own class, then match against the actual bakes.
// Empty classes keep their seed, including on trees with fewer than K forks.
fn cluster<const K: usize>(shapes: &[Shape]) -> ([usize; K], Vec<usize>) {
    let mut sources = std::array::from_fn(|i| (2 * i + 1) * shapes.len() / (2 * K));
    let mut centers = sources.map(|i| shapes[i]);
    let mut slots = vec![usize::MAX; shapes.len()];
    for _ in 0..12 {
        let mut counts = [0; K];
        let mut sums = [[0.; DIMENSIONS]; K];
        let mut changed = false;
        for (slot, s) in slots.iter_mut().zip(shapes) {
            let k = nearest(s, &centers);
            changed |= *slot != k;
            *slot = k;
            counts[k] += 1;
            for (sum, v) in sums[k].iter_mut().zip(s) {
                *sum += v;
            }
        }
        if !changed {
            break;
        }
        for k in 0..K {
            if counts[k] != 0 {
                centers[k] = sums[k].map(|n| n / counts[k] as f32);
            }
        }
    }
    let mut best = [f32::INFINITY; K];
    for (i, &k) in slots.iter().enumerate() {
        let d = distance(&shapes[i], &centers[k]);
        if d < best[k] {
            sources[k] = i;
            best[k] = d;
        }
    }
    let bakes = sources.map(|i| shapes[i]);
    for (slot, shape) in slots.iter_mut().zip(shapes) {
        *slot = nearest(shape, &bakes);
    }
    (sources, slots)
}

pub(super) fn assign<'a, const K: usize>(
    model: &Model,
    shoots: &[CrownShoot],
    branches: impl Iterator<Item = (Frame, Tips<'a>, usize)>,
) -> ([usize; K], Vec<usize>) {
    let shapes: Vec<_> = branches
        .map(|(frame, tips, start)| shape(&frame, model, tips, &shoots[start..start + tips.len()]))
        .collect();
    cluster(&shapes)
}

#[cfg(test)]
mod tests;
