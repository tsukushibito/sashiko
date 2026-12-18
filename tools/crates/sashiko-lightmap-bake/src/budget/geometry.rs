use crate::{Mesh, Result, SurfaceSample};
use glam::{Vec2, Vec3};
use std::collections::{HashMap, VecDeque};

type PointKey = [u32; 3];
type Edge = [PointKey; 2];
pub(super) fn key(p: Vec3) -> PointKey {
    p.to_array().map(|v| if v == 0. { 0 } else { v.to_bits() })
}
fn edge(a: Vec3, b: Vec3) -> Edge {
    let mut pair = [key(a), key(b)];
    pair.sort_unstable();
    pair
}

#[derive(Clone)]
pub(super) struct Face {
    pub mesh: usize,
    pub source: usize,
    pub world: [Vec3; 3],
    pub bary: [Vec3; 3],
    pub uv: [Vec2; 3],
    pub normal: Vec3,
    pub source_normals: [Vec3; 3],
    pub area: f32,
}
impl Face {
    pub(super) fn containing_barycentric(&self, uv: Vec2) -> Option<Vec3> {
        let [a, b, c] = self.uv;
        let ab = b - a;
        let ac = c - a;
        let ap = uv - a;
        let det = ab.perp_dot(ac);
        let y = ap.perp_dot(ac) / det;
        let z = ab.perp_dot(ap) / det;
        let bary = Vec3::new(1. - y - z, y, z);
        (bary.min_element() >= 0.).then_some(bary)
    }

    pub(super) fn nearest_edge(&self, uv: Vec2, extent: Vec2) -> (f32, Vec3) {
        let mut best = f32::INFINITY;
        let mut bary = Vec3::X;
        for i in 0..3 {
            let j = (i + 1) % 3;
            let delta = (self.uv[j] - self.uv[i]) * extent;
            let offset = (uv - self.uv[i]) * extent;
            let t = (offset.dot(delta) / delta.length_squared()).clamp(0., 1.);
            let dist = (offset - t * delta).length_squared();
            if dist < best {
                best = dist;
                bary = Vec3::ZERO;
                bary[i] = 1. - t;
                bary[j] = t;
            }
        }
        (best, bary)
    }
    pub fn atlas_uv(
        &self,
        origin: Vec2,
        dims: Vec2,
        page: Vec2,
        rotated: bool,
    ) -> Option<[Vec2; 3]> {
        let uv = self.uv.map(|v| {
            let local = v * dims;
            let pixel = if rotated {
                Vec2::new(dims.y - local.y, local.x)
            } else {
                local
            };
            (origin + pixel) / page
        });
        ((uv[1] - uv[0]).perp_dot(uv[2] - uv[0]) > 0.).then_some(uv)
    }

    pub fn at(&self, b: Vec3) -> SurfaceSample {
        SurfaceSample {
            position: interpolate(self.world, b).to_array(),
            normal: interpolate(self.source_normals, interpolate(self.bary, b))
                .try_normalize()
                .filter(|n| n.dot(self.normal) > 0.)
                .unwrap_or(self.normal)
                .to_array(),
        }
    }
}
pub(super) fn interpolate<T>(v: [T; 3], b: Vec3) -> T
where
    T: Copy + std::ops::Mul<f32, Output = T> + std::ops::Add<Output = T>,
{
    v[0] * b.x + v[1] * b.y + v[2] * b.z
}

// Positive-area intersection on the separating axes. A shared edge is allowed.
fn overlaps(a: [Vec2; 3], b: [Vec2; 3]) -> bool {
    for t in [a, b] {
        for i in 0..3 {
            let axis = (t[(i + 1) % 3] - t[i]).perp();
            let project = |tri: [Vec2; 3]| {
                let v = tri.map(|p| (p - t[i]).dot(axis));
                (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]))
            };
            let (lo, hi) = project(a);
            let (other_lo, other_hi) = project(b);
            if hi <= other_lo || other_hi <= lo {
                return false;
            }
        }
    }
    true
}

#[derive(Clone)]
pub(super) struct Island {
    pub faces: Vec<Face>,
    pub extent: Vec2,
    pub area: f32,
    pub projected_area: f32,
}
impl Island {
    pub(super) fn normalized(mut faces: Vec<Face>) -> Result<Self> {
        let lo = faces
            .iter()
            .flat_map(|f| f.uv)
            .fold(Vec2::INFINITY, Vec2::min);
        let hi = faces
            .iter()
            .flat_map(|f| f.uv)
            .fold(Vec2::NEG_INFINITY, Vec2::max);
        let extent = hi - lo;
        if !extent.is_finite() || extent.min_element() <= 0. {
            return Err("unrepresentable chart projection".into());
        }
        for f in &mut faces {
            f.uv = f.uv.map(|u| (u - lo) / extent);
        }
        let projected_area: f32 = faces
            .iter()
            .map(|f| {
                let [a, b, c] = f.uv;
                (b - a).perp_dot(c - a) * 0.5 * extent.x * extent.y
            })
            .sum();
        let area: f32 = faces.iter().map(|f| f.area).sum();
        if !projected_area.is_normal() || projected_area <= 0. || !area.is_normal() {
            return Err("unrepresentable surface area".into());
        }
        Ok(Self {
            faces,
            extent,
            area,
            projected_area,
        })
    }
    // Extend an uncovered texel to the closest triangle within this chart.
    pub fn receiver(&self, uv: Vec2) -> SurfaceSample {
        let (f, b) = self.receiver_face(uv);
        f.at(b)
    }

    pub fn receiver_face(&self, uv: Vec2) -> (&Face, Vec3) {
        let mut best = f32::INFINITY;
        let mut owner = (&self.faces[0], Vec3::X);
        for face in &self.faces {
            if let Some(bary) = face.containing_barycentric(uv) {
                return (face, bary);
            }
            let (dist, bary) = face.nearest_edge(uv, self.extent);
            if dist < best {
                best = dist;
                owner = (face, bary);
            }
        }
        owner
    }
}

pub(super) fn sliver(mut face: Face) -> Island {
    let world = face.world.map(|p| p.as_dvec3());
    let lengths = std::array::from_fn::<_, 3, _>(|i| world[i].distance_squared(world[(i + 1) % 3]));
    let i = (0..3)
        .max_by(|&i, &j| lengths[i].total_cmp(&lengths[j]))
        .unwrap();
    let j = (i + 1) % 3;
    let k = (i + 2) % 3;
    let base = world[j] - world[i];
    let offset = world[k] - world[i];
    face.uv[i] = Vec2::ZERO;
    face.uv[j] = Vec2::X;
    face.uv[k] = Vec2::new((offset.dot(base) / lengths[i]).clamp(0., 1.) as f32, 1.);
    let length = lengths[i].sqrt();
    let extent = Vec2::new(length as f32, (offset.cross(base).length() / length) as f32);
    Island {
        area: face.area,
        projected_area: face.area,
        extent,
        faces: vec![face],
    }
}

pub(super) fn charts(meshes: &[Mesh]) -> Result<Vec<Island>> {
    build_charts(meshes, false)
}

pub(super) fn build_charts(meshes: &[Mesh], isolate_slivers: bool) -> Result<Vec<Island>> {
    let mut charts = Vec::new();
    for (mesh, m) in meshes.iter().enumerate() {
        let tris: Vec<_> = m.triangles.iter().map(|t| t.map(Vec3::from)).collect();
        let mut edges: HashMap<Edge, Vec<usize>> = HashMap::new();
        let mut normals = Vec::new();
        for (i, t) in tris.iter().enumerate() {
            let cross = (t[1] - t[0]).cross(t[2] - t[0]);
            normals.push(cross.try_normalize().ok_or("invalid triangle normal")?);
            for k in 0..3 {
                edges.entry(edge(t[k], t[(k + 1) % 3])).or_default().push(i);
            }
        }
        let mut used = vec![false; tris.len()];
        let mut order: Vec<_> = (0..tris.len()).collect();
        order.sort_unstable_by_key(|&i| tris[i].map(key));
        for seed in order {
            if used[seed] {
                continue;
            }
            let normal = normals[seed];
            let anchor = tris[seed][0];
            let axis = if normal.x.abs() < 0.9 {
                Vec3::X
            } else {
                Vec3::Z
            };
            let u = (axis - normal * normal.dot(axis)).normalize();
            let v = normal.cross(u);
            let mut faces: Vec<Face> = Vec::new();
            let mut pending = VecDeque::from([seed]);
            while let Some(i) = pending.pop_front() {
                if used[i] || faces.len() >= 128 || normal.dot(normals[i]) < 0.72 {
                    continue;
                }
                let t = tris[i];
                let uv = t.map(|p| Vec2::new((p - anchor).dot(u), (p - anchor).dot(v)));
                if faces.iter().any(|f| overlaps(f.uv, uv)) {
                    continue;
                }
                used[i] = true;
                let area = (t[1] - t[0]).cross(t[2] - t[0]).length() * 0.5;
                faces.push(Face {
                    mesh,
                    source: i,
                    world: t,
                    bary: [Vec3::X, Vec3::Y, Vec3::Z],
                    uv,
                    area,
                    normal: normals[i],
                    source_normals: [normals[i]; 3],
                });
                for k in 0..3 {
                    let linked = &edges[&edge(t[k], t[(k + 1) % 3])];
                    if linked.len() == 2 {
                        pending.extend(linked.iter().copied().filter(|&id| !used[id]));
                    }
                }
            }
            if !isolate_slivers {
                charts.push(Island::normalized(faces)?);
                continue;
            }
            let lo = faces
                .iter()
                .flat_map(|f| f.uv)
                .fold(Vec2::INFINITY, Vec2::min);
            let hi = faces
                .iter()
                .flat_map(|f| f.uv)
                .fold(Vec2::NEG_INFINITY, Vec2::max);
            faces.retain_mut(|f| {
                let [a, b, c] = f.uv.map(|p| (p - lo) / (hi - lo));
                let u = b - a;
                let v = c - a;
                // Bound FP32 edge-rounding error at the largest atlas offset
                // with a one-texel chart. Give unresolved slivers their own axes.
                if u.perp_dot(v) > 0.001 * (u.abs() + v.abs()).element_sum() + 1e-6 {
                    return true;
                }
                charts.push(sliver(f.clone()));
                false
            });
            if !faces.is_empty() {
                charts.push(Island::normalized(faces)?);
            }
        }
    }
    if charts.is_empty() {
        return Err("empty lightmap scene".into());
    }
    Ok(charts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::subdivision::{Cut, subdivide};
    #[test]
    fn split_receivers_interpolate_original_corner_normals() {
        let mut face = Face {
            mesh: 0,
            source: 0,
            world: [Vec3::ZERO, Vec3::X, Vec3::Y],
            bary: [Vec3::X, (Vec3::X + Vec3::Y) * 0.5, Vec3::Z],
            uv: [Vec2::ZERO, Vec2::X, Vec2::Y],
            normal: Vec3::Z,
            source_normals: [Vec3::Z, (Vec3::X + Vec3::Z).normalize(), Vec3::Z],
            area: 0.5,
        };
        let expected = (face.source_normals[0] + face.source_normals[1]).normalize();
        assert!(Vec3::from(face.at(Vec3::Y).normal).abs_diff_eq(expected, 1e-6));
        face.source_normals = [-Vec3::Z; 3];
        assert_eq!(face.at(Vec3::Y).normal, Vec3::Z.to_array());
    }

    #[test]
    fn sliver_uses_full_chart_height_at_the_edge_of_a_large_atlas() {
        let triangles = vec![[[0., 0., 0.], [1., 1., 0.], [0.5000001, 0.5, 0.]]];
        let m = Mesh {
            triangles,
            diffuse: [1.; 3],
            emission: [0.; 3],
        };
        let charts = build_charts(&[m], true).unwrap();
        let face = &charts[0].faces[0];
        assert!(
            face.atlas_uv(Vec2::splat(4092.), Vec2::ONE, Vec2::splat(4096.), false)
                .is_some()
        );
        assert!(charts[0].extent.min_element() > 0.);
    }

    #[test]
    fn refinement_preserves_shared_edges_and_source_coordinates() {
        let a = [0., 0., 0.];
        let b = [1., 0., 0.];
        let c = [0., 1., 0.];
        let d = [0., 0., 1.];
        let m = Mesh {
            triangles: vec![[a, b, c], [b, a, d]],
            diffuse: [1.; 3],
            emission: [0.; 3],
        };
        let charts = charts(std::slice::from_ref(&m)).unwrap();
        assert_eq!(charts.len(), 2);
        let split = subdivide(
            &charts,
            &[
                Some(Cut { axis: 0, at: 0.5 }),
                Some(Cut { axis: 0, at: 0.25 }),
            ],
        )
        .unwrap();
        let mut from = [0.; 2];
        let mut shared = HashMap::new();
        for chart in split.charts {
            for (i, f) in chart.faces.iter().enumerate() {
                for prior in &chart.faces[..i] {
                    assert!(!overlaps(f.uv, prior.uv));
                }
                from[f.source] += f.area;
                for k in 0..3 {
                    let t = m.triangles[f.source].map(Vec3::from);
                    assert!(interpolate(t, f.bary[k]).distance(f.world[k]) < 1e-6);
                    let q = f.world[k];
                    let r = f.world[(k + 1) % 3];
                    if q.y == 0. && r.y == 0. && q.z == 0. && r.z == 0. {
                        *shared.entry(edge(q, r)).or_insert(0) += 1;
                    }
                }
            }
        }
        assert_eq!(from, [0.5; 2]);
        assert_eq!(shared.len(), 3);
        assert!(shared.values().all(|&n| n == 2));
    }
}
