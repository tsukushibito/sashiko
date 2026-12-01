//! Bake the neighbouring surface into the one-texel filter footprint along a
//! spatial page cut. The extra vertices exist only in the offline rasterizer.
use super::*;
use glam::{DVec2, DVec3};

#[derive(Clone, Copy)]
struct Edge {
    face: [u32; 3],
    receiver: usize,
    lower: bool,
    ends: [DVec2; 2],
}

#[derive(Default)]
pub(super) struct Seams {
    // Source placement, LOD, model-space axis and exact cut coordinate.
    planes: BTreeMap<(usize, usize, usize, u32), Vec<Edge>>,
}

impl Seams {
    #[allow(clippy::too_many_arguments)]
    pub fn collect(
        &mut self,
        source: usize,
        level: usize,
        receiver: usize,
        mesh: &MeshBlob,
        offset: u32,
        winding: [usize; 3],
        cut_planes: Option<&HashSet<(usize, u32)>>,
    ) {
        let (min, max) = bounds(mesh.vertices.iter().map(|v| v.position.into()));
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let face = winding.map(|k| triangle[k]);
            for k in 0..3 {
                let indices = [face[k], face[(k + 1) % 3], face[(k + 2) % 3]];
                let [a, b] = [indices[0], indices[1]].map(|i| mesh.vertices[i as usize].position);
                for axis in 0..3 {
                    if a[axis] != b[axis] {
                        continue;
                    }
                    let coord = if a[axis] == 0. { 0 } else { a[axis].to_bits() };
                    let third = mesh.vertices[indices[2] as usize].position[axis];
                    let boundary = a[axis] == min[axis] || a[axis] == max[axis];
                    let lower = if let Some(planes) = cut_planes {
                        if third == a[axis] || (!boundary && !planes.contains(&(axis, coord))) {
                            continue;
                        }
                        third < a[axis]
                    } else {
                        if !boundary || min[axis] == max[axis] {
                            continue;
                        }
                        a[axis] == max[axis]
                    };
                    let ends = [a, b]
                        .map(|p| DVec2::new(p[(axis + 1) % 3] as f64, p[(axis + 2) % 3] as f64));
                    if ends[0] == ends[1] {
                        continue;
                    }
                    self.planes
                        .entry((source, level, axis, coord))
                        .or_default()
                        .push(Edge {
                            ends,
                            face: indices.map(|i| offset + i),
                            receiver,
                            lower,
                        });
                }
            }
        }
    }

    pub fn fill(self, receivers: &mut [StaticReceiver]) -> Result<(), Error> {
        for (_, mut edges) in self.planes {
            let (lo, hi) = edges.iter().flat_map(|e| e.ends).fold(
                (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            );
            let axis = usize::from(hi.y - lo.y > hi.x - lo.x);
            let min = |e: &Edge| e.ends[0][axis].min(e.ends[1][axis]);
            let max = |e: &Edge| e.ends[0][axis].max(e.ends[1][axis]);
            edges.sort_by(|a, b| min(a).total_cmp(&min(b)));
            let mut active: Vec<Edge> = Vec::new();
            for a in edges {
                active.retain(|b| max(b) >= min(&a));
                for &b in &active {
                    if a.lower == b.lower || a.receiver == b.receiver {
                        continue;
                    }
                    // Children can be split again. Match overlapping subsegments,
                    // even if only one child gained a new vertex on the old cut.
                    if let (Some(range), Some(reverse)) =
                        (overlap(a.ends, b.ends), overlap(b.ends, a.ends))
                    {
                        fill_side(receivers, a, b, range)?;
                        fill_side(receivers, b, a, reverse)?;
                    }
                }
                active.push(a);
            }
        }
        Ok(())
    }
}

fn overlap([a, b]: [DVec2; 2], [c, d]: [DVec2; 2]) -> Option<[f64; 2]> {
    let axis = b - a;
    let len = axis.length();
    // Intersections along repeated cuts were rounded to model-space f32.
    let tolerance = [a, b, c, d]
        .iter()
        .map(|p| p.abs().max_element())
        .fold(len, f64::max)
        * f64::from(f32::EPSILON)
        * 2.;
    let direction = axis / len;
    if (d - c).dot(direction) >= 0.
        || [c, d]
            .iter()
            .any(|p| (*p - a).perp_dot(direction).abs() > tolerance)
    {
        return None;
    }
    let lo = ((d - a).dot(direction) / len).max(0.);
    let hi = ((c - a).dot(direction) / len).min(1.);
    (hi > lo).then_some([lo, hi])
}

fn unit_uv(v: LightmapVertex) -> DVec2 {
    Vec2::from(v.lightmap_uv).as_dvec2()
}
fn position(v: LightmapVertex) -> DVec3 {
    Vec3::from(v.position).as_dvec3()
}

fn fill_side(
    receivers: &mut [StaticReceiver],
    dest: Edge,
    source: Edge,
    [lo, hi]: [f64; 2],
) -> Result<(), Error> {
    let dst = &receivers[dest.receiver];
    let destination = dest.face.map(|id| dst.vertices[id as usize]);
    let neighbour = source
        .face
        .map(|id| receivers[source.receiver].vertices[id as usize]);
    let size = DVec2::from_array(dst.extent.map(f64::from));
    let [a, b, c] = destination.map(position);
    let [d, e, f] = neighbour.map(position);
    // At authored creases the two charts must keep independent filtering.
    let face_normal = (b - a).cross(c - a).normalize_or_zero();
    let near_normal = (e - d).cross(f - d).normalize_or_zero();
    if face_normal.dot(near_normal) < 0.9999 {
        return Ok(());
    }
    let edge = b - a;
    let length = edge.length();
    if length == 0. {
        return Ok(());
    }
    let axis = edge / length;
    let height = (c - a).cross(axis).length();
    if height == 0. {
        return Ok(());
    }
    let [u, v, w] = destination.map(|p| unit_uv(p) * size);
    let uv_edge = v - u;
    let normal = uv_edge.perp().normalize_or_zero() * -uv_edge.perp_dot(w - u).signum();
    if normal == DVec2::ZERO {
        return Ok(());
    }
    // Unfold the neighbour around the shared edge into the destination chart.
    let project_line = |p: DVec3| u + uv_edge * ((p - a).dot(axis) / length);
    let projected = [
        project_line(d),
        project_line(e),
        project_line(f) - (w - project_line(c)) * ((f - a).cross(axis).length() / height),
    ];
    let [p, q, r] = projected;
    let area = (q - p).perp_dot(r - p);
    if area.abs() <= 1e-12 {
        return Ok(());
    }
    let weights = |x: DVec2| {
        [
            (q - x).perp_dot(r - x) / area,
            (r - x).perp_dot(p - x) / area,
            (p - x).perp_dot(q - x) / area,
        ]
    };
    let start = u + uv_edge * lo;
    let end = u + uv_edge * hi;
    let mut polygon = vec![start, end, end + normal, start + normal];
    for corner in 0..3 {
        let mut clipped = Vec::new();
        if let Some(&last) = polygon.last() {
            let mut a = last;
            let mut wa = weights(a)[corner];
            for &b in &polygon {
                let wb = weights(b)[corner];
                if (wa < 0.) != (wb < 0.) {
                    clipped.push(a + (b - a) * (wa / (wa - wb)));
                }
                if wb >= 0. {
                    clipped.push(b);
                }
                a = b;
                wa = wb;
            }
        }
        polygon = clipped;
    }
    if polygon.len() < 3 {
        return Ok(());
    }
    let target = &mut receivers[dest.receiver];
    let first = u32::try_from(target.vertices.len())?;
    u32::try_from(target.vertices.len() + polygon.len())?;
    for point in polygon.iter().copied() {
        let bary = weights(point);
        let interp =
            |values: [f32; 3]| (0..3).map(|j| f64::from(values[j]) * bary[j]).sum::<f64>() as f32;
        let position = std::array::from_fn(|k| interp(neighbour.map(|v| v.position[k])));
        let normal = Vec3::from_array(std::array::from_fn(|k| {
            interp(neighbour.map(|v| v.normal[k]))
        }))
        .normalize_or_zero();
        if normal == Vec3::ZERO {
            target.vertices.truncate(first as usize);
            return Ok(());
        }
        let material_uv = std::array::from_fn(|k| interp(neighbour.map(|v| v.material_uv[k])));
        target.vertices.push(LightmapVertex {
            position,
            normal: normal.to_array(),
            material_uv,
            lightmap_uv: (point / size)
                .clamp(DVec2::ZERO, DVec2::ONE)
                .as_vec2()
                .to_array(),
        });
    }
    for k in 2..polygon.len() as u32 {
        let tri = [first, first + k - 1, first + k];
        let v = tri.map(|i| target.vertices[i as usize]);
        let [x, y, z] = v.map(unit_uv);
        if (y - x).perp_dot(z - x) != 0. {
            target.indices.extend(tri);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_pixel_padding_follows_opposite_geometry_across_t_junction() {
        let base = |pts: [[f32; 2]; 3], uv: [[f32; 2]; 3]| StaticReceiver {
            placement: 0,
            extent: [16, 16],
            material: 0,
            double_sided: false,
            indices: vec![0, 1, 2],
            vertices: (0..3)
                .map(|i| LightmapVertex {
                    position: [pts[i][0], pts[i][1], 0.],
                    normal: [0., 0., 1.],
                    material_uv: pts[i],
                    lightmap_uv: uv[i],
                })
                .collect(),
        };
        let mut receivers = [
            base(
                [[0., 0.], [4., 0.], [2., 2.]],
                [[0.25, 0.5], [0.75, 0.5], [0.5, 0.75]],
            ),
            base(
                [[2., 0.], [0., 0.], [0., -1.]],
                [[0.7, 0.5], [0.2, 0.5], [0.2, 0.2]],
            ),
        ];
        let edge = |r: usize, lo: bool| Edge {
            receiver: r,
            lower: lo,
            face: [0, 1, 2],
            ends: [0, 1].map(|i| Vec2::from(receivers[r].vertices[i].material_uv).as_dvec2()),
        };
        let mut seams = Seams::default();
        seams
            .planes
            .insert((0, 0, 0, 0), vec![edge(0, true), edge(1, false)]);
        seams.fill(&mut receivers).unwrap();
        assert!(receivers.iter().all(|r| r.indices.len() > 3));
        let strip = &receivers[0].vertices[3..];
        assert!(strip.iter().any(|v| (v.position[1] + 0.5).abs() < 1e-6));
        assert!(
            strip
                .iter()
                .all(|v| v.position[0] <= 2. && v.lightmap_uv[1] >= 0.5 - 1. / 16.)
        );
    }
}
