//! Reuse continuous material UVs as independent lightmap charts. Tiling, folds,
//! mirrored islands and missing UVs are all valid material inputs.
use super::geometry::{self, Face, Island};
use crate::{Mesh, Result};
use glam::{DVec2, Vec2, Vec3};
use std::collections::HashMap;

fn root(parents: &mut [usize], mut i: usize) -> usize {
    while i != parents[i] {
        parents[i] = parents[parents[i]];
        i = parents[i];
    }
    i
}

fn overlap(a: [Vec2; 3], b: [Vec2; 3]) -> bool {
    let a = a.map(|p| p.as_dvec2());
    let b = b.map(|p| p.as_dvec2());
    for tri in [a, b] {
        for i in 0..3 {
            let axis = (tri[(i + 1) % 3] - tri[i]).perp();
            let interval = |p: [DVec2; 3]| {
                let v = p.map(|p| (p - tri[i]).dot(axis));
                (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]))
            };
            let (lo, hi) = interval(a);
            let (other_lo, other_hi) = interval(b);
            if hi <= other_lo || other_hi <= lo {
                return false;
            }
        }
    }
    true
}

fn add_island(mut faces: Vec<Face>, charts: &mut Vec<Island>, isolate: bool) -> Result<()> {
    // Sweep along U. Isolate faces whose UV interiors collide with a previously
    // accepted face; each such face will get its own guarded parameterization.
    let minimum = |f: &Face| f.uv.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    faces.sort_by(|a, b| minimum(a).total_cmp(&minimum(b)));
    let mut active = Vec::<([Vec2; 3], Vec2, Vec2)>::new();
    faces.retain(|f| {
        let lo = f.uv[0].min(f.uv[1]).min(f.uv[2]);
        let hi = f.uv[0].max(f.uv[1]).max(f.uv[2]);
        active.retain(|(_, _, max)| max.x > lo.x);
        if active
            .iter()
            .any(|(tri, min, max)| min.y < hi.y && max.y > lo.y && overlap(*tri, f.uv))
        {
            charts.push(geometry::sliver(f.clone()));
            return false;
        }
        active.push((f.uv, lo, hi));
        true
    });
    let mut island = Island::normalized(faces)?;
    if isolate {
        island.faces.retain(|f| {
            let [a, b, c] = f.uv;
            let (u, v) = (b - a, c - a);
            if u.perp_dot(v) > 0.001 * (u.abs() + v.abs()).element_sum() + 1e-6 {
                return true;
            }
            charts.push(geometry::sliver(f.clone()));
            false
        });
        if island.faces.is_empty() {
            return Ok(());
        }
        // Recompute area and aspect in the original parameter space.
        for face in &mut island.faces {
            face.uv = face.uv.map(|p| p * island.extent);
        }
        island = Island::normalized(island.faces)?;
    }
    charts.push(island);
    Ok(())
}

pub(super) fn build(
    meshes: &[Mesh],
    uvs: &[Vec<[[f32; 2]; 3]>],
    isolate: bool,
) -> Result<Vec<Island>> {
    let mut charts = Vec::new();
    for (mesh, (m, coords)) in meshes.iter().zip(uvs).enumerate() {
        let start = charts.len();
        let mut parents: Vec<_> = (0..m.triangles.len()).collect();
        let mut edges = HashMap::new();
        let mut faces = Vec::new();
        for (source, (t, uv)) in m.triangles.iter().zip(coords).enumerate() {
            let world = t.map(Vec3::from);
            let cross = (world[1] - world[0]).cross(world[2] - world[0]);
            let normal = cross.try_normalize().ok_or("invalid lightmap triangle")?;
            let mut uv = uv.map(Vec2::from);
            let det = (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]);
            if det < 0. {
                for p in &mut uv {
                    p.x = -p.x;
                }
            }
            let f = Face {
                mesh,
                source,
                world,
                uv,
                normal,
                source_normals: [normal; 3],
                area: cross.length() * 0.5,
                bary: [Vec3::X, Vec3::Y, Vec3::Z],
            };
            if !det.is_normal() {
                charts.push(geometry::sliver(f));
                continue;
            }
            let keys = std::array::from_fn::<_, 3, _>(|k| {
                (
                    geometry::key(world[k]),
                    uv[k]
                        .to_array()
                        .map(|x| if x == 0. { 0 } else { x.to_bits() }),
                )
            });
            for k in 0..3 {
                let mut edge = [keys[k], keys[(k + 1) % 3]];
                edge.sort_unstable();
                if let Some(other) = edges.insert((edge, det < 0.), source) {
                    let a = root(&mut parents, source);
                    let b = root(&mut parents, other);
                    parents[a] = b;
                }
            }
            faces.push(f);
        }
        let mut islands = std::collections::BTreeMap::<usize, Vec<Face>>::new();
        for f in faces {
            islands
                .entry(root(&mut parents, f.source))
                .or_default()
                .push(f);
        }
        for (_, faces) in islands {
            add_island(faces, &mut charts, isolate)?;
        }
        // A per-face/repeated texture layout can fragment more than the geometric
        // unwrap. Keep the cheaper chart topology for this receiver.
        if charts.len() - start > m.triangles.len().div_ceil(128) {
            let mut geometric = geometry::build_charts(std::slice::from_ref(m), isolate)?;
            if geometric.len() < charts.len() - start {
                charts.truncate(start);
                for c in &mut geometric {
                    for f in &mut c.faces {
                        f.mesh = mesh;
                    }
                }
                charts.extend(geometric);
            }
        }
    }
    Ok(charts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coincident_texture_islands_on_separate_surfaces_get_independent_guards() {
        let tris = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let m = Mesh {
            triangles: vec![tris, tris.map(|[x, y, z]| [x, y, z + 1.])],
            diffuse: [1.; 3],
            emission: [0.; 3],
        };
        let charts = build(&[m], &[vec![[[0., 0.], [1., 0.], [0., 1.]]; 2]], false).unwrap();
        assert_eq!(charts.len(), 2);
        assert_ne!(charts[0].faces[0].source, charts[1].faces[0].source);
    }

    #[test]
    fn folded_chart_isolates_positive_area_overlaps() {
        let face = |source, uv: [Vec2; 3]| Face {
            source,
            mesh: 0,
            world: uv.map(|p| p.extend(0.)),
            uv,
            normal: Vec3::Z,
            source_normals: [Vec3::Z; 3],
            area: 0.5,
            bary: [Vec3::X, Vec3::Y, Vec3::Z],
        };
        let a = [Vec2::ZERO, Vec2::X, Vec2::Y];
        let mut out = Vec::new();
        add_island(
            vec![face(0, a), face(1, a.map(|p| p + Vec2::splat(0.1)))],
            &mut out,
            false,
        )
        .unwrap();
        assert_eq!(out.len(), 2);
    }
    #[test]
    fn curved_strip_keeps_a_single_guarded_island_in_mirrored_uvs() {
        let m = Mesh {
            triangles: vec![
                [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                [[0., 1., 0.], [1., 0., 0.], [0.5, 0.5, 1.]],
            ],
            diffuse: [1.; 3],
            emission: [0.; 3],
        };
        let uv = vec![
            [[0., 0.], [-1., 0.], [0., 1.]],
            [[0., 1.], [-1., 0.], [-1., 1.]],
        ];
        let charts = build(&[m], &[uv], false).unwrap();
        assert_eq!(charts.len(), 1);
        assert_eq!(charts[0].faces.len(), 2);
        assert!(charts[0].faces.iter().all(|f| {
            f.atlas_uv(Vec2::ZERO, Vec2::splat(8.), Vec2::splat(32.), false)
                .is_some()
        }));
    }
}
