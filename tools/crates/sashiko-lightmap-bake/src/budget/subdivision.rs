use super::geometry::{Face, Island, key};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub(super) struct Cut {
    pub axis: usize,
    pub at: f32,
}

pub(super) struct Subdivision {
    pub charts: Vec<Island>,
    pub children: Vec<std::ops::Range<usize>>,
}

#[derive(Clone, Copy)]
struct Corner {
    world: Vec3,
    uv: Vec2,
    bary: Vec3,
}

fn endpoints(face: &Face, i: usize) -> [usize; 2] {
    let j = (i + 1) % 3;
    if key(face.world[i]) < key(face.world[j]) {
        [i, j]
    } else {
        [j, i]
    }
}

impl Cut {
    // Parameter in the canonical world-edge order, so both incident faces
    // generate the identical position even if their UVs have different seams.
    fn intersection(self, f: &Face, [a, b]: [usize; 2]) -> Option<f64> {
        let (a, b) = (f.uv[a][self.axis], f.uv[b][self.axis]);
        (self.at > a.min(b) && self.at < a.max(b))
            .then(|| (f64::from(self.at) - f64::from(a)) / (f64::from(b) - f64::from(a)))
    }
}

fn triangulate(polygon: &[Corner], source: &Face, extent: Vec2, out: &mut Vec<Face>) {
    let emit = |t: [Corner; 3], out: &mut Vec<Face>| {
        let [a, b, c] = t.map(|p| p.world);
        out.push(Face {
            world: [a, b, c],
            bary: t.map(|p| p.bary),
            uv: t.map(|p| p.uv * extent),
            area: (b - a).cross(c - a).length() * 0.5,
            ..source.clone()
        });
    };
    if polygon.len() < 3 {
        return;
    }
    // Prefer a corner fan. Collinear vertices along original mesh edges must
    // survive for conformity; if all fans degenerate, fan around the interior.
    for start in 0..polygon.len() {
        let corner = |i: usize| polygon[(start + i) % polygon.len()];
        if (1..polygon.len() - 1)
            .all(|i| (corner(i).uv - corner(0).uv).perp_dot(corner(i + 1).uv - corner(0).uv) > 0.)
        {
            for i in 1..polygon.len() - 1 {
                emit([corner(0), corner(i), corner(i + 1)], out);
            }
            return;
        }
    }
    let n = polygon.len() as f32;
    let centre = Corner {
        world: polygon.iter().map(|v| v.world).sum::<Vec3>() / n,
        uv: polygon.iter().map(|v| v.uv).sum::<Vec2>() / n,
        bary: polygon.iter().map(|v| v.bary).sum::<Vec3>() / n,
    };
    for (i, &a) in polygon.iter().enumerate() {
        emit([a, polygon[(i + 1) % polygon.len()], centre], out);
    }
}

pub(super) fn subdivide(input: &[Island], marked: &[Option<Cut>]) -> Option<Subdivision> {
    let mut edges = HashMap::<_, Vec<f64>>::new();
    for (chart, &split) in input.iter().zip(marked) {
        if let Some(cut) = split {
            for f in &chart.faces {
                for i in 0..3 {
                    let ends = endpoints(f, i);
                    if let Some(t) = cut.intersection(f, ends) {
                        let marks = edges
                            .entry((f.mesh, ends.map(|v| key(f.world[v]))))
                            .or_default();
                        if !marks.contains(&t) {
                            marks.push(t);
                        }
                    }
                }
            }
        }
    }
    for marks in edges.values_mut() {
        marks.sort_by(f64::total_cmp);
    }
    let mut out = Vec::new();
    let mut children = Vec::with_capacity(input.len());
    for (chart, &split) in input.iter().zip(marked) {
        let start = out.len();
        let mut parts: [Vec<Face>; 2] = Default::default();
        for f in &chart.faces {
            let mut boundary = Vec::new();
            for i in 0..3 {
                boundary.push(Corner {
                    world: f.world[i],
                    uv: f.uv[i],
                    bary: f.bary[i],
                });
                let ends = endpoints(f, i);
                let [a, b] = ends;
                if let Some(marks) = edges.get(&(f.mesh, ends.map(|v| key(f.world[v])))) {
                    for n in 0..marks.len() {
                        let t = marks[if i == a { n } else { marks.len() - 1 - n }];
                        let mut uv = f.uv[a].as_dvec2().lerp(f.uv[b].as_dvec2(), t).as_vec2();
                        if let Some(cut) = split.filter(|c| c.intersection(f, ends) == Some(t)) {
                            uv[cut.axis] = cut.at;
                        }
                        boundary.push(Corner {
                            world: f.world[a]
                                .as_dvec3()
                                .lerp(f.world[b].as_dvec3(), t)
                                .as_vec3(),
                            uv,
                            bary: f.bary[a].as_dvec3().lerp(f.bary[b].as_dvec3(), t).as_vec3(),
                        });
                    }
                }
            }
            if let Some(cut) = split {
                for (i, part) in parts.iter_mut().enumerate() {
                    if !f.uv.iter().any(|p| {
                        if i == 0 {
                            p[cut.axis] < cut.at
                        } else {
                            p[cut.axis] > cut.at
                        }
                    }) {
                        continue;
                    }
                    let polygon: Vec<_> = boundary
                        .iter()
                        .copied()
                        .filter(|p| {
                            if i == 0 {
                                p.uv[cut.axis] <= cut.at
                            } else {
                                p.uv[cut.axis] >= cut.at
                            }
                        })
                        .collect();
                    triangulate(&polygon, f, chart.extent, part);
                }
            } else {
                triangulate(&boundary, f, chart.extent, &mut parts[0]);
            }
        }
        for faces in parts {
            if !faces.is_empty() {
                // A proposed cut can collapse at FP32 precision even when the
                // source mesh is valid. Keep the intact layout in that case.
                let island = Island::normalized(faces).ok()?;
                for f in &island.faces {
                    let [a, b, c] = f.bary.map(|v| Vec2::new(v.y, v.z));
                    let [p, q, r] = f.uv;
                    if !f.area.is_normal()
                        || (b - a).perp_dot(c - a) <= 0.
                        || (q - p).perp_dot(r - p) <= 0.
                    {
                        return None;
                    }
                }
                out.push(island);
            }
        }
        children.push(start..out.len());
    }
    Some(Subdivision {
        charts: out,
        children,
    })
}
