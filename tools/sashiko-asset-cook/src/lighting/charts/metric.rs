use super::*;

// Reserve independent filtering footprints for narrow surfaces whose material
// UVs would otherwise sample the neighboring face's irradiance.
pub(super) fn scales(
    scene: &ScenePackage,
    config: &Settings,
    store: &ObjectStore,
    cache: &mut MeshCache,
) -> Result<HashMap<Digest, f64>, Error> {
    let mut result = HashMap::new();
    if !config.metric_charts && !config.volumes.iter().any(|v| v.metric_charts) {
        return Ok(result);
    }
    for placement in &scene.placements {
        if config.probe_primitives.contains(&placement.primitive) {
            continue;
        }
        let source = scene.primitives[placement.primitive].mesh;
        let mesh = mesh(store, cache, source)?;
        let t = transform(placement.transform)?;
        let (min, max) = bounds(
            mesh.vertices
                .iter()
                .map(|v| Vec3::from(t.transform_point(v.position))),
        );
        let multiplier = config
            .volumes
            .iter()
            .filter(|v| (config.metric_charts || v.metric_charts) && v.touches(min, max))
            .map(|v| v.multiplier)
            .max_by(f32::total_cmp)
            .unwrap_or(if config.metric_charts { 1. } else { 0. });
        if multiplier == 0. {
            continue;
        }
        // Upper bound on the transform's largest singular value via the row
        // sums of A^T A. Exact for rotation with independent axis scales.
        let axes: [_; 3] = std::array::from_fn(|i| {
            glam::DVec3::from(Vec3::from_array(
                placement.transform[i][..3].try_into().unwrap(),
            ))
        });
        let scale = axes
            .iter()
            .map(|a| axes.iter().map(|b| a.dot(*b).abs()).sum::<f64>())
            .fold(0., f64::max)
            .sqrt()
            * f64::from(multiplier)
            * f64::from(config.texels_per_metre.unwrap_or(16.));
        let density = result.entry(source.hash).or_insert(0.0_f64);
        *density = density.max(scale);
    }
    Ok(result)
}

type Chart = (MeshBlob, Repair);

const LIMIT: u32 = 2046;

struct Island {
    level: usize,
    faces: Vec<(usize, [glam::DVec2; 3])>,
    size: [u32; 2],
}

// Only traverse manifold edges with opposite winding.
fn neighbours<K: Copy + Ord + std::hash::Hash>(
    triangles: &[[u32; 3]],
    key: impl Fn(u32) -> K,
) -> Vec<[Option<usize>; 3]> {
    let mut result = vec![[None; 3]; triangles.len()];
    let mut edges = HashMap::new();
    for (id, face) in triangles.iter().enumerate() {
        let pos = face.map(&key);
        for edge in 0..3 {
            let (a, b) = (pos[edge], pos[(edge + 1) % 3]);
            if a == b {
                continue;
            }
            let entry = edges
                .entry((a.min(b), a.max(b)))
                .or_insert((0, [(0, 0, false); 2]));
            if entry.0 < 2 {
                entry.1[entry.0] = (id, edge, a < b);
            }
            entry.0 += 1;
        }
    }
    for (count, [(a, i, forward), (b, j, other)]) in edges.into_values() {
        if count == 2 && forward != other {
            result[a][i] = Some(b);
            result[b][j] = Some(a);
        }
    }
    result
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
    let linked = neighbours(tris, |index| index);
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
        let altitude =
            density * (area * det.abs()).sqrt() / u.length().max(v.length()).max((v - u).length());
        visited.push(!aspect.is_finite() || aspect > 4.25 || altitude < 0.004);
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
        let collision = polygons.iter().enumerate().any(|(i, (lo, hi, _, uv))| {
            active.retain(|&j| polygons[j].1.x > lo.x);
            let overlaps = active.iter().any(|&j| {
                let (p, q, _, other) = &polygons[j];
                p.y < hi.y && q.y > lo.y && super::overlaps(uv, other)
            });
            active.push(i);
            overlaps
        });
        if collision {
            continue;
        }
        let (area, uv_area) = members.iter().fold((0., 0.), |(a, b), &i| {
            (a + metrics[i].0, b + metrics[i].1.abs())
        });
        let scale = density * (area / uv_area).sqrt();
        let lo = polygons
            .iter()
            .fold(glam::DVec2::splat(f64::INFINITY), |a, p| a.min(p.0));
        let hi = polygons.iter().fold(lo, |a, p| a.max(p.1));
        let span = (hi - lo) * scale;
        if span.max_element() > f64::from(LIMIT - 4) {
            continue;
        }
        let stretch = span.max(glam::DVec2::ONE) / span;
        let faces: Vec<_> = polygons
            .into_iter()
            .map(|(_, _, id, uv)| (id, uv.map(|v| (v - lo) * scale * stretch)))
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
        });
    }
    result
}

fn robust(uv: &[glam::DVec2; 3]) -> bool {
    let a = uv[1] - uv[0];
    let b = uv[2] - uv[0];
    a.perp_dot(b).abs() > 0.002 * a.length().max(b.length()).max((b - a).length())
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
            for &id in adjacent[parent].iter().flatten() {
                // Bound the quadratic overlap test on densely tessellated surfaces.
                if assigned[id] || faces.len() >= 256 {
                    continue;
                }
                let [a, b, c] = points(id);
                if (b - a).cross(c - a).normalize_or_zero().dot(normal) < 0.985 {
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
        if faces.len() == 1 {
            // Preserve a texel across thin triangles and degenerate source faces.
            let uv = &mut faces[0].1;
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
            return Err(
                "metric lightmap island exceeds a page; tile the receiver or lower its density"
                    .into(),
            );
        }
        let size = span.to_array().map(|x| x.ceil().max(1.) as u32 + 4);
        result.push(Island { level, faces, size });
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
                minimum: 0,
            },
        ));
    }
    all.sort_by_key(|island| {
        (
            std::cmp::Reverse(island.size[1]),
            std::cmp::Reverse(island.size[0]),
        )
    });
    let area: u64 = all
        .iter()
        .map(|i| u64::from(i.size[0]) * u64::from(i.size[1]))
        .sum();
    let widest = all.iter().map(|i| i.size[0]).max().unwrap_or(1);
    let width = widest.max((area as f64).sqrt().ceil() as u32).min(LIMIT);
    let (mut x, mut y, mut row) = (0, 0, 0);
    for island in all {
        if x + island.size[0] > width {
            y += row;
            x = 0;
            row = 0;
        }
        if y + island.size[1] > LIMIT {
            return Err(
                "metric lightmap islands exceed a page; lower density or split the mesh".into(),
            );
        }
        let offset = glam::dvec2(f64::from(x) + 1.5, f64::from(y) + 1.5);
        let source = if island.level == 0 {
            high
        } else {
            low.unwrap()
        };
        let (mesh, repair) = &mut charts[island.level];
        let mut remap = HashMap::new();
        for (id, uv) in island.faces {
            for (corner, coord) in uv.into_iter().enumerate() {
                let at = 3 * id + corner;
                let index = source.indices[at];
                let dest = remap.entry(index).or_insert_with(|| {
                    let dest = mesh.vertices.len() as u32;
                    mesh.vertices.push(source.vertices[index as usize]);
                    repair.uv.push((offset + coord).as_vec2().to_array());
                    dest
                });
                mesh.indices[at] = *dest;
            }
        }
        x += island.size[0];
        row = row.max(island.size[1]);
    }
    let size = width.max(y + row);
    for (_, chart) in &mut charts {
        chart.minimum = size;
        for uv in &mut chart.uv {
            *uv = uv.map(|x| x / size as f32);
        }
    }
    let mut charts = charts.into_iter();
    Ok((charts.next().unwrap(), charts.next()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let uv =
            |i: usize| glam::Vec2::from(chart.uv[mesh.indices[i] as usize]) * chart.minimum as f32;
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
            let points = chart
                .uv
                .iter()
                .map(|uv| glam::Vec2::from(*uv) * chart.minimum as f32);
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
}
