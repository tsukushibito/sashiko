use super::*;
mod packing;
mod quantization;
use crate::lighting::topology::neighbours;

type Chart = (MeshBlob, Repair);

const LIMIT: u32 = 2046;

struct Island {
    level: usize,
    faces: Vec<(usize, [glam::DVec2; 3])>,
    size: [u32; 2],
    minimum_applied: bool,
}

// Use a continuous material parameterization as a starting point when its
// Jacobian is well conditioned. Its original coordinates and density never
// enter the atlas: scale each island to its measured square metres.
fn parameterized_islands(
    mesh: &MeshBlob,
    level: usize,
    density: f64,
    assigned: &mut [bool],
) -> Vec<Island> {
    let tris = mesh.indices.as_chunks::<3>().0;
    let position = |i: u32| Vec3::from(mesh.vertices[i as usize].position).as_dvec3();
    let coords = |id: usize| tris[id].map(|i| Vec2::from(mesh.vertices[i as usize].uv).as_dvec2());
    let mut metrics = Vec::with_capacity(tris.len());
    let linked = neighbours(tris, |index| {
        let v = mesh.vertices[index as usize];
        [
            v.position[0],
            v.position[1],
            v.position[2],
            v.uv[0],
            v.uv[1],
        ]
        .map(|x| if x == 0. { 0 } else { x.to_bits() })
    });
    let mut visited = Vec::with_capacity(tris.len());
    for (id, tri) in tris.iter().enumerate() {
        let [p, q, r] = tri.map(position);
        let [a, b, c] = coords(id);
        let (u, v) = (b - a, c - a);
        let (x, y) = (q - p, r - p);
        let cross = x.cross(y);
        let area = cross.length();
        let det = u.perp_dot(v);
        let aspect = ((x * v.y - y * u.y).length_squared() + (y * u.x - x * v.x).length_squared())
            / (det.abs() * area);
        metrics.push((area, det, cross.normalize_or_zero()));
        let world_edge = density * x.length().max(y.length()).max((x - y).length());
        let uv_edge = u.length().max(v.length()).max((v - u).length());
        let altitude = density * (area * det.abs()).sqrt() / uv_edge;
        visited
            .push(!aspect.is_finite() || (aspect > 4.25 && world_edge > 1.) || altitude < 0.0005);
    }
    let mut result = Vec::new();
    for seed in 0..tris.len() {
        if visited[seed] {
            continue;
        }
        visited[seed] = true;
        let mut members = vec![seed];
        let (base_area, base_det, _) = metrics[seed];
        let mut cursor = 0;
        while cursor < members.len() {
            let id = members[cursor];
            cursor += 1;
            for &other in linked[id].iter().flatten() {
                if visited[other] {
                    continue;
                }
                let (area, det, n) = metrics[other];
                let ratio = (area * base_det) / (det * base_area);
                if !(0.5..=2.).contains(&ratio) || metrics[id].2.dot(n) < 0.5 {
                    continue;
                }
                visited[other] = true;
                members.push(other);
            }
        }
        if members.len() < 4 {
            continue;
        }
        let mut polygons: Vec<_> = members
            .iter()
            .map(|&id| {
                let uv = coords(id);
                let [a, b, c] = uv;
                (a.min(b).min(c), a.max(b).max(c), id, uv)
            })
            .collect();
        polygons.sort_unstable_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.2.cmp(&b.2)));
        let mut active: Vec<usize> = Vec::new();
        // A folded face only disqualifies that face. Discarding its entire UV
        // component can give thousands of well-parameterized faces private gutters.
        let mut kept = HashSet::new();
        for (i, (lo, hi, id, uv)) in polygons.iter().enumerate() {
            active.retain(|&j| polygons[j].1.x > lo.x);
            if !active.iter().any(|&j| {
                let (p, q, _, other) = &polygons[j];
                p.y < hi.y && q.y > lo.y && super::overlaps(uv, other)
            }) {
                kept.insert(*id);
                active.push(i);
            }
        }
        // Removing folds can disconnect an island. Give each surviving
        // component its own bounds, area scale, and filtering footprint.
        for seed in members {
            if !kept.remove(&seed) {
                continue;
            }
            let mut component = vec![seed];
            let mut cursor = 0;
            while cursor < component.len() {
                let id = component[cursor];
                cursor += 1;
                for &other in linked[id].iter().flatten() {
                    if kept.remove(&other) {
                        component.push(other);
                    }
                }
            }
            if component.len() < 4 {
                continue;
            }
            let mut lo = glam::DVec2::splat(f64::INFINITY);
            let mut hi = glam::DVec2::splat(f64::NEG_INFINITY);
            let mut area_ratio = 0.0_f64;
            for &id in &component {
                area_ratio = area_ratio.max(metrics[id].0 / metrics[id].1.abs());
                for uv in coords(id) {
                    lo = lo.min(uv);
                    hi = hi.max(uv);
                }
            }
            // Use the most compressed face, so every triangle meets the
            // requested world-area density after this shared unwrap.
            let scale = density * area_ratio.sqrt();
            let span = (hi - lo) * scale;
            if span.max_element() > f64::from(LIMIT - 4) {
                continue;
            }
            let stretch = span.max(glam::DVec2::ONE) / span;
            let faces: Vec<_> = component
                .into_iter()
                .map(|id| (id, coords(id).map(|v| (v - lo) * scale * stretch)))
                .collect();
            if faces.iter().any(|(_, uv)| !robust(uv)) {
                continue;
            }
            for (id, _) in &faces {
                assigned[*id] = true;
            }
            result.push(Island {
                level,
                faces,
                size: span.to_array().map(|v| v.ceil().max(1.) as u32 + 4),
                minimum_applied: span.min_element() < 1.,
            });
        }
    }
    result
}

fn robust(uv: &[glam::DVec2; 3]) -> bool {
    let a = uv[1] - uv[0];
    let b = uv[2] - uv[0];
    a.perp_dot(b).abs() > 0.0005 * a.length().max(b.length()).max((b - a).length())
}

fn islands(
    mesh: &MeshBlob,
    level: usize,
    density: f64,
    thin_sheet: bool,
) -> Result<Vec<Island>, Error> {
    let triangles = mesh.indices.as_chunks::<3>().0;
    let points = |face: usize| {
        triangles[face].map(|i| Vec3::from(mesh.vertices[i as usize].position).as_dvec3())
    };
    let adjacent = neighbours(triangles, |i| {
        mesh.vertices[i as usize]
            .position
            .map(|x| if x == 0. { 0 } else { x.to_bits() })
    });
    let mut assigned = vec![false; triangles.len()];
    let mut result = if thin_sheet {
        Vec::new()
    } else {
        parameterized_islands(mesh, level, density, &mut assigned)
    };
    for seed in 0..triangles.len() {
        if assigned[seed] {
            continue;
        }
        let p = points(seed);
        let edges = [p[1] - p[0], p[2] - p[1], p[0] - p[2]];
        let k = (0..3)
            .max_by(|&a, &b| {
                edges[a]
                    .length_squared()
                    .total_cmp(&edges[b].length_squared())
            })
            .unwrap();
        let normal = edges[0].cross(p[2] - p[0]).normalize_or_zero();
        let u = edges[k].normalize_or_zero();
        let v = normal.cross(u);
        let project = |q: glam::DVec3| {
            let delta = q - p[k];
            glam::dvec2(delta.dot(u), delta.dot(v)) * density
        };
        let mut faces = vec![(seed, p.map(project))];
        assigned[seed] = true;
        let mut next = 0;
        // At a 2046-texel atlas offset, rounding can flatten a sliver.
        // Isolate those faces so the private one-texel minimum applies.
        while robust(&faces[0].1) && next < faces.len() {
            let parent = faces[next].0;
            next += 1;
            for (edge, neighbour) in adjacent[parent].iter().enumerate() {
                let Some(id) = *neighbour else { continue };
                // Bound the quadratic overlap test on densely tessellated surfaces.
                if assigned[id] || faces.len() >= 256 {
                    continue;
                }
                let [a, b, c] = points(id);
                let face_normal = (b - a).cross(c - a).normalize_or_zero();
                let alignment = face_normal.dot(normal);
                // A gently curved, smoothly shaded surface can share a projection.
                // Bound its area stretch and keep a gutter across hard normal seams.
                // The shared area scale below compensates for foreshortening.
                if alignment < 0.985
                    && (alignment < 30_f64.to_radians().cos()
                        || ![edge, (edge + 1) % 3].into_iter().all(|corner| {
                            let vertex = mesh.vertices[triangles[parent][corner] as usize];
                            triangles[id].iter().any(|&i| {
                                let other = mesh.vertices[i as usize];
                                vertex.position == other.position && vertex.normal == other.normal
                            })
                        }))
                {
                    continue;
                }
                let uv = [a, b, c].map(project);
                if !robust(&uv) || faces.iter().any(|(_, other)| super::overlaps(other, &uv)) {
                    continue;
                }
                assigned[id] = true;
                faces.push((id, uv));
            }
        }
        let mut minimum_applied = false;
        if faces.len() > 1 {
            let max_ratio = faces.iter().fold(1.0_f64, |ratio, (id, uv)| {
                let [a, b, c] = points(*id);
                let area = (b - a).cross(c - a).length();
                let projected = (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs();
                ratio.max(area * density * density / projected)
            });
            let scale = max_ratio.sqrt();
            for (_, uv) in &mut faces {
                for p in uv {
                    *p *= scale;
                }
            }
        } else {
            // Preserve a texel across thin triangles and degenerate source faces.
            let uv = &mut faces[0].1;
            minimum_applied = uv[(k + 1) % 3].x < 1. || uv[(k + 2) % 3].y < 1.;
            uv[(k + 1) % 3].x = uv[(k + 1) % 3].x.max(1.);
            uv[(k + 2) % 3].y = uv[(k + 2) % 3].y.max(1.);
        }
        let mut lo = glam::DVec2::splat(f64::INFINITY);
        let mut hi = glam::DVec2::splat(f64::NEG_INFINITY);
        for p in faces.iter().flat_map(|(_, uv)| uv) {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let span = hi - lo;
        let stretch = span.max(glam::DVec2::ONE) / span.max(glam::DVec2::splat(f64::MIN_POSITIVE));
        for (_, uv) in &mut faces {
            for p in uv {
                *p = (*p - lo) * stretch;
            }
        }
        if span.max_element() > f64::from(LIMIT - 4) {
            return Err(PageOverflow.into());
        }
        let size = span.to_array().map(|x| x.ceil().max(1.) as u32 + 4);
        result.push(Island {
            level,
            faces,
            size,
            minimum_applied: minimum_applied || span.min_element() < 1.,
        });
    }
    Ok(result)
}

pub(super) fn pack(
    high: &MeshBlob,
    low: Option<&MeshBlob>,
    density: f64,
    thin_sheet: bool,
) -> Result<(Chart, Option<Chart>), Error> {
    let mut charts = Vec::new();
    let mut all = Vec::new();
    for (level, mesh) in std::iter::once(high).chain(low).enumerate() {
        all.extend(islands(mesh, level, density, thin_sheet)?);
        charts.push((
            MeshBlob {
                vertices: Vec::new(),
                indices: vec![0; mesh.indices.len()],
            },
            Repair {
                uv: Vec::new(),
                minimum: [0; 2],
                density: Some(density),
                metric_stats: MetricChartStats::default(),
            },
        ));
    }
    packing::split_sparse(&mut all);
    let (size, placements) = loop {
        let (size, placements) = packing::layout(&mut all)?;
        if quantization::verify(&mut all, &placements, size, high, low, density)? {
            break (size, placements);
        }
    };
    let extent = glam::DVec2::from(size.map(f64::from));
    for (island, placement) in all.into_iter().zip(placements) {
        let source = if island.level == 0 {
            high
        } else {
            low.unwrap()
        };
        let (mesh, repair) = &mut charts[island.level];
        repair.metric_stats.islands += 1;
        if island.minimum_applied {
            repair.metric_stats.minimum_islands += 1;
            repair.metric_stats.minimum_faces += island.faces.len();
        }
        let mut remap = HashMap::new();
        for (id, uv) in island.faces {
            for (corner, coord) in uv.into_iter().enumerate() {
                let at = 3 * id + corner;
                let index = source.indices[at];
                let dest = remap.entry(index).or_insert_with(|| {
                    let dest = mesh.vertices.len() as u32;
                    mesh.vertices.push(source.vertices[index as usize]);
                    repair.uv.push(
                        (placement.map(coord, island.size) / extent)
                            .as_vec2()
                            .to_array(),
                    );
                    dest
                });
                mesh.indices[at] = *dest;
            }
        }
    }
    for (_, chart) in &mut charts {
        chart.minimum = size;
    }
    let mut charts = charts.into_iter();
    Ok((charts.next().unwrap(), charts.next()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gentle_bend_shares_a_chart_only_when_the_edge_normals_match() {
        let mut mesh = MeshBlob {
            vertices: [
                [0., 0., 0.],
                [1., 0., 0.],
                [0., 1., 0.],
                [1., 0., 0.],
                [0., 0., 0.],
                [0., -1., 0.4],
            ]
            .map(|position| sashiko_asset::MeshVertex {
                position,
                normal: [0., 0., 1.],
                ..Default::default()
            })
            .to_vec(),
            indices: (0..6).collect(),
        };
        let ((_, smooth), _) = pack(&mesh, None, 16., true).unwrap();
        assert_eq!(smooth.metric_stats.islands, 1);
        // A normal seam at even one endpoint must retain separate footprints.
        mesh.vertices[3].normal = [0., 0.6, 0.8];
        let ((_, crease), _) = pack(&mesh, None, 16., true).unwrap();
        assert_eq!(crease.metric_stats.islands, 2);
    }

    #[test]
    fn adjacent_coplanar_faces_share_an_edge_but_a_fold_has_a_gutter() {
        let mesh = MeshBlob {
            vertices: [
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 1., 0.],
                [0., 1., 0.],
                [1., 1., 1.],
            ]
            .map(|position| sashiko_asset::MeshVertex {
                position,
                ..Default::default()
            })
            .to_vec(),
            indices: vec![0, 1, 2, 0, 2, 3, 2, 1, 4],
        };
        let ((mesh, chart), _) = pack(&mesh, None, 8., true).unwrap();
        assert_eq!(mesh.indices[0], mesh.indices[3]);
        assert_eq!(mesh.indices[2], mesh.indices[4]);
        let uv = |i: usize| {
            glam::Vec2::from(chart.uv[mesh.indices[i] as usize])
                * glam::Vec2::from(chart.minimum.map(|n| n as f32))
        };
        assert!(((uv(1) - uv(0)).length() - 8.).abs() < 1e-4);
        assert!((uv(6) - uv(2)).length() >= 3.);
    }

    #[test]
    fn narrow_faces_have_independent_filter_footprints_across_lods() {
        let input = MeshBlob {
            vertices: [[0., 0., 0.], [0.19, 0., 0.], [0.19, 3.6, 0.]]
                .map(|position| sashiko_asset::MeshVertex {
                    position,
                    uv: [0.5; 2],
                    ..Default::default()
                })
                .to_vec(),
            indices: vec![0, 1, 2],
        };
        let ((high, a), low) = pack(&input, Some(&input), 4., true).unwrap();
        let (_, b) = low.unwrap();
        assert_eq!(a.minimum, b.minimum);
        assert!(high.vertices.iter().all(|v| v.uv == [0.5; 2]));
        let bounds = |chart: &Repair| {
            let points = chart.uv.iter().map(|uv| {
                glam::Vec2::from(*uv) * glam::Vec2::from(chart.minimum.map(|n| n as f32))
            });
            points.fold(
                (glam::Vec2::splat(f32::INFINITY), glam::Vec2::ZERO),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            )
        };
        let (amin, amax) = bounds(&a);
        let (bmin, bmax) = bounds(&b);
        for span in [amax - amin, bmax - bmin] {
            assert!(span.x >= 3.6 * 4. && span.y >= 0.99999);
        }
        assert!(amax.x + 3. <= bmin.x || amax.y + 3. <= bmin.y);
    }

    #[test]
    fn a_sloped_face_in_a_planar_chart_keeps_its_world_area_density() {
        let input = MeshBlob {
            vertices: [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.11]]
                .map(|position| sashiko_asset::MeshVertex {
                    position,
                    ..Default::default()
                })
                .to_vec(),
            indices: vec![0, 1, 2, 0, 2, 3],
        };
        let ((mesh, chart), _) = pack(&input, None, 32., true).unwrap();
        assert_eq!(chart.metric_stats.islands, 1);
        for &tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| Vec3::from(mesh.vertices[i as usize].position).as_dvec3());
            let [u, v, w] = tri.map(|i| {
                Vec2::from(chart.uv[i as usize]).as_dvec2()
                    * glam::DVec2::from(chart.minimum.map(f64::from))
            });
            let density = ((v - u).perp_dot(w - u).abs() / (b - a).cross(c - a).length()).sqrt();
            assert!(density >= 31.99998, "{density}");
        }
    }
}
