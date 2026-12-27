//! A continuous collar and buttress roots. Sample the upper envelope of
//! the curved, tapering roots in polar coordinates from the lowest ring of
//! the stem down to a buried edge. The sleeve shares the stem's indices,
//! bark chart, derivative frame, wind weights and seam.
use super::*;

fn horizontal(p: Vec3) -> Vec3 {
    Vec3::new(p.x(), 0., p.z())
}
fn union(a: f32, b: f32, r: f32) -> f32 {
    a.max(b) + (r - (a - b).abs()).max(0.).powi(2) / (4. * r)
}
fn elevation(p: Vec3, root: &Limb, tree: &Scaffold, r: f32) -> f32 {
    let mut previous = root.base;
    let mut size = root.radius;
    let mut y = -1.4 * r;
    for b in &tree.bones[root.start..root.start + root.count] {
        let edge = b.tip - previous;
        let d = horizontal(edge);
        let t = ((p - previous).dot(d) / d.dot(d).max(1e-8)).clamp(0., 1.);
        let center = previous + edge * t;
        let q = horizontal(p - center);
        let w = size + (b.radius - size) * t;
        let radial = q.dot(q) / (w * w + 0.014 * r * r);
        // An oval cross-section, with steep flanks buried below the
        // ground. The centre is rounded even under a grazing light.
        let crest = center.y() + w * (0.965 - 0.46 * radial - 0.24 * radial * radial);
        y = y.max(crest);
        previous = b.tip;
        size = b.radius;
    }
    y
}

pub(super) fn sweep(wood: &mut Mesh, tree: &Scaffold, sides: usize, rows: usize, r: f32) {
    let offset = wood.vertices.len();
    let stride = sides + 1;
    let ring = |i: usize| if i == 0 { 0 } else { offset + (i - 1) * stride };
    let roots: Vec<_> = tree.limbs.iter().filter(|l| l.root).collect();
    let collar = wood.vertices[..stride].to_vec();
    for i in 1..=rows {
        let t = i as f32 / rows as f32;
        let advance = (0.248 * t + 0.752 * t * t) * 5.82;
        for (j, base) in collar.iter().enumerate() {
            let d = horizontal(base.position).normalize_or_zero();
            let p = horizontal(base.position) + d * (advance * r);
            // Continue the slope of the trunk before curving into the
            // buttress. Offset successive contours where the old roots
            // kink and swell; both sides of the UV seam use the same p.
            let twist = (2.8 * d.x() - 5.3 * d.z() + advance * 1.5).sin();
            let blend = 1. - (-(3.26 + 0.54 * twist) * advance.powf(0.72)).exp();
            let bed = -r * (0.18 + 0.46 * advance);
            let mut height = bed;
            for root in &roots {
                let h = elevation(p, root, tree, r);
                height = union(height, h, 0.244 * r);
            }
            let mut v = *base;
            let lump = (13.4 * p.x() / r + (4.3 * p.z() / r).cos()).sin()
                * (6.4 * p.z() / r + twist).cos();
            let y = base.position.y() + (height + 0.032 * r * lump - base.position.y()) * blend;
            v.position = p + Vec3::Y * y;
            let prev = &wood.vertices[ring(i - 1) + j];
            v.uv[1] = prev.uv[1] + (v.position - prev.position).length() / 1.30;
            v.wind[0] *= (1. - blend).powi(2);
            wood.vertices.push(v);
            if j != 0 {
                let a = (ring(i) + j) as u32;
                let b = (ring(i - 1) + j) as u32;
                wood.indices.extend([a - 1, a, b, b, b - 1, a - 1]);
            }
        }
    }
    for i in 0..=rows {
        for j in 0..=sides {
            let k = ring(i) + j;
            let p = |i: usize, j: usize| wood.vertices[ring(i) + j].position;
            let around = p(i, (j + 1) % sides) - p(i, (j + sides - 1) % sides);
            let up = if i == 0 {
                wood.vertices[stride + j].position
            } else {
                p(i - 1, j)
            } - p((i + 1).min(rows), j);
            let normal = facing(around.cross(up), Vec3::Y);
            wood.vertices[k].normal = normal;
            wood.vertices[k].tangent = tangent_frame(normal, around, -1.);
        }
    }
}
