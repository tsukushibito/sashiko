//! Offline world/local DDGI fields. Distances and index bounds are evaluated
//! in double precision. Exact intersections use the original FP32 triangles.
use crate::bvh::Bvh;
use glam::{DVec3, UVec3};
use rayon::prelude::*;
use sashiko_renderer::ddgi_sdf::{SdfGrid, Triangle};
use std::io;

fn point(p: [f32; 3]) -> DVec3 {
    DVec3::from(p.map(f64::from))
}
fn distance2(p: DVec3, [a, b, c]: [DVec3; 3]) -> f64 {
    let n = (b - a).cross(c - a);
    let edges = [(a, b - a), (b, c - b), (c, a - c)];
    if n.length_squared() > 0. && edges.iter().all(|&(a, e)| e.cross(p - a).dot(n) >= 0.) {
        return n.dot(p - a).powi(2) / n.length_squared();
    }
    edges
        .iter()
        .map(|&(a, e)| {
            let t = if e == DVec3::ZERO {
                0.
            } else {
                ((p - a).dot(e) / e.length_squared()).clamp(0., 1.)
            };
            (p - a - t * e).length_squared()
        })
        .fold(f64::INFINITY, f64::min)
}

// Half-open projected edges count a shared diagonal once.
fn crossing(p: DVec3, mut t: [DVec3; 3]) -> Option<f64> {
    let edge = |a: DVec3, b: DVec3, q: DVec3| (b.y - a.y) * (q.z - a.z) - (b.z - a.z) * (q.y - a.y);
    let det = edge(t[0], t[1], t[2]);
    if det == 0. {
        return None;
    }
    if det < 0. {
        t.swap(1, 2);
    }
    let mut x = 0.;
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        let w = edge(a, b, p);
        if w < 0. || (w == 0. && !(a.z < b.z || (a.z == b.z && a.y < b.y))) {
            return None;
        }
        x += w * t[(i + 2) % 3].x;
    }
    Some(x / det.abs())
}

/// Cook an opaque static union or a rigid local mesh. Use closed only for
/// watertight solids. Sheets (including curtains) use unsigned clearance.
pub fn cook_ddgi_sdf(triangles: &[Triangle], width: f32, closed: bool) -> io::Result<SdfGrid> {
    let bad = || io::Error::new(io::ErrorKind::InvalidInput, "invalid or oversized DDGI SDF");
    if triangles.is_empty() || triangles.len() > 8_000_000 || !(1e-5..=1e5).contains(&width) {
        return Err(bad());
    }
    let h = f64::from(width);
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = -lo;
    for &p in triangles.iter().flatten() {
        let p = point(p);
        if !p.is_finite() || p.abs().max_element() > h * 100_000. {
            return Err(bad());
        }
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let origin = (((lo / h).floor() - 2.) * h).as_vec3();
    let o = origin.as_dvec3();
    let dims = ((hi - o) / h).ceil().as_uvec3() + 2;
    let [nx, ny, nz] = dims.to_array().map(|n| n as usize);
    let cells = nx
        .checked_mul(ny)
        .and_then(|n| n.checked_mul(nz))
        .ok_or_else(bad)?;
    if dims.max_element() > 4096 || cells > 48_000_000 {
        return Err(bad());
    }
    let mut sorted: Vec<_> = triangles
        .iter()
        .enumerate()
        .map(|(i, &positions)| crate::Triangle {
            positions,
            uv: [[0.; 2]; 3],
            material: i,
        })
        .collect();
    let bvh = Bvh::new(&mut sorted).map_err(|_| bad())?;
    let mut field = vec![(0f32, 0u32); cells];
    field
        .par_chunks_mut(nx)
        .enumerate()
        .for_each(|(row, values)| {
            let mut p = o + (DVec3::new(0., (row % ny) as f64, (row / ny) as f64) + 0.5) * h;
            let mut crossings = vec![];
            if closed {
                let mut at = 0;
                while let Some(node) = bvh.0.get(at) {
                    if p.y < node.lo[1] as f64
                        || p.y > node.hi[1] as f64
                        || p.z < node.lo[2] as f64
                        || p.z > node.hi[2] as f64
                    {
                        at = node.escape as usize;
                        continue;
                    }
                    for t in &sorted[node.start as usize..(node.start + node.count) as usize] {
                        if let Some(x) = crossing(p, t.positions.map(point)) {
                            crossings.push(x);
                        }
                    }
                    at += 1;
                }
                crossings.sort_by(f64::total_cmp);
            }
            let mut upper = f64::INFINITY;
            for v in values {
                let mut d2 = upper * upper;
                let mut at = 0;
                while let Some(node) = bvh.0.get(at) {
                    let delta = p - p.clamp(point(node.lo), point(node.hi));
                    if delta.length_squared() >= d2 {
                        at = node.escape as usize;
                        continue;
                    }
                    for t in &sorted[node.start as usize..(node.start + node.count) as usize] {
                        d2 = d2.min(distance2(p, t.positions.map(point)));
                    }
                    at += 1;
                }
                let d = d2.sqrt();
                upper = d + h * 1.000001;
                v.0 = if crossings.partition_point(|&x| x < p.x) % 2 == 1 {
                    -d
                } else {
                    d
                } as f32;
                p.x += h;
            }
        });
    // Inflate the half diagonal slightly for intersections on cell boundaries.
    // Count first, then fill disjoint ranges in stable input order.
    let visit = |f: &mut dyn FnMut(usize, u32)| {
        for (id, &tri) in triangles.iter().enumerate() {
            let t = tri.map(|p| (point(p) - o) / h);
            let min = (t[0].min(t[1]).min(t[2]) - 0.002).floor().as_uvec3();
            let max = (t[0].max(t[1]).max(t[2]) + 0.002).floor().as_uvec3();
            for z in min.z..=max.z {
                for y in min.y..=max.y {
                    for x in min.x..=max.x {
                        let pos = UVec3::new(x, y, z);
                        if distance2(pos.as_dvec3() + 0.5, t) <= 0.76 {
                            f(x as usize + nx * (y as usize + ny * z as usize), id as u32);
                        }
                    }
                }
            }
        }
    };
    visit(&mut |i, _| field[i].1 += 1);
    let mut total = 0u32;
    for v in &mut field {
        total = total
            .checked_add(v.1)
            .filter(|n| *n <= 96_000_000)
            .ok_or_else(bad)?;
        v.1 = total;
    }
    let mut indices = vec![0; total as usize];
    visit(&mut |i, id| {
        field[i].1 -= 1;
        indices[field[i].1 as usize] = id;
    });
    SdfGrid::encode(
        origin.to_array(),
        width,
        dims.to_array(),
        &field,
        &indices,
        triangles,
        closed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_solid_and_two_sided_sheet() {
        let mut faces = Vec::new();
        for axis in 0..3 {
            for x in [-1., 1.] {
                let p = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[y, z]| {
                    let mut v = [x, y, z];
                    v.rotate_left(axis);
                    v
                });
                faces.extend([[p[0], p[1], p[2]], [p[0], p[2], p[3]]]);
            }
        }
        for closed in [false, true] {
            let grid = cook_ddgi_sdf(&faces, 0.5, closed).unwrap();
            let data = grid.bytes();
            let signed =
                |i: usize| f32::from_le_bytes(data[48 + 8 * i..52 + 8 * i].try_into().unwrap());
            assert_eq!(
                signed(3 + 8 * (3 + 8 * 3)),
                if closed { -0.75 } else { 0.75 }
            );
            assert_eq!(signed(3 + 8 * (3 + 8)), 0.25);
            assert_eq!(grid.triangles().collect::<Vec<_>>(), faces);
            assert!(SdfGrid::decode(data[..data.len() - 1].to_vec()).is_err());
        }
        assert!(cook_ddgi_sdf(&faces, 0., false).is_err());
    }
}
