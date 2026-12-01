use super::*;
mod metric;
pub(super) mod split;

#[derive(Debug)]
pub(super) struct PageOverflow;

impl std::fmt::Display for PageOverflow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("metric lightmap islands exceed a page; split the mesh")
    }
}

impl std::error::Error for PageOverflow {}

#[derive(Clone, Copy, Default, PartialEq, Serialize)]
pub(super) struct MetricChartStats {
    pub(super) islands: usize,
    pub(super) minimum_islands: usize,
    pub(super) minimum_faces: usize,
}

#[derive(PartialEq)]
pub(super) struct Repair {
    pub uv: Vec<[f32; 2]>,
    pub minimum: [u32; 2],
    pub density: Option<f64>,
    pub metric_stats: MetricChartStats,
}

fn register(
    generated: &mut HashMap<Digest, Repair>,
    key: Digest,
    chart: Repair,
) -> Result<(), Error> {
    match generated.entry(key) {
        std::collections::hash_map::Entry::Occupied(existing) if existing.get() != &chart => {
            Err("shared mesh requires incompatible generated lightmap charts".into())
        }
        entry => {
            entry.or_insert(chart);
            Ok(())
        }
    }
}

// Strict separating-axis test. A shared vertex or edge is a valid chart seam.
pub(super) fn overlaps(a: &[glam::DVec2; 3], b: &[glam::DVec2; 3]) -> bool {
    [(a, b), (b, a)].into_iter().all(|(face, other)| {
        (0..3).all(|i| {
            let origin = face[i];
            let edge = face[(i + 1) % 3] - origin;
            let side = edge.perp_dot(face[(i + 2) % 3] - origin).signum();
            other.iter().any(|v| side * edge.perp_dot(*v - origin) > 0.)
        })
    })
}

struct ChartPlan {
    // Face order matches the index buffer. Flat authored UVs get a private cell.
    faces: Vec<(usize, bool)>,
    cells: usize,
    terrain: bool,
}

fn coordinates(v: sashiko_asset::MeshVertex, terrain: bool) -> glam::DVec2 {
    let uv = if terrain {
        [v.position[0], v.position[2]]
    } else {
        v.uv
    };
    Vec2::from(uv).as_dvec2()
}

fn plan(mesh: &MeshBlob, terrain: bool) -> ChartPlan {
    plan_with(mesh, terrain, |v| coordinates(v, terrain))
}

fn plan_with(
    mesh: &MeshBlob,
    terrain: bool,
    coords: impl Fn(sashiko_asset::MeshVertex) -> glam::DVec2,
) -> ChartPlan {
    let triangles = mesh.indices.as_chunks::<3>().0;
    let mut faces = vec![(0, false); triangles.len()];
    let mut ordered = Vec::with_capacity(triangles.len());
    for (index, face) in triangles.iter().enumerate() {
        let vs = face.map(|i| mesh.vertices[i as usize]);
        let [p, q, r] = vs.map(|v| Vec3::from(v.position).as_dvec3());
        // Only coincident points stay coincident after any rounded placement.
        if p == q || p == r || q == r {
            continue;
        }
        let [a, b, c] = vs.map(&coords);
        if (b - a).perp_dot(c - a) == 0. {
            faces[index].1 = true;
        } else {
            ordered.push((a.min(b).min(c), a.max(b).max(c), [a, b, c], index));
        }
    }
    // Colour the UV intersection graph during an X sweep. Triangles sharing
    // only an edge can stay in the same cell and keep their shared vertices.
    ordered.sort_unstable_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.3.cmp(&b.3)));
    let mut active: Vec<usize> = Vec::new();
    let mut used_at = Vec::new();
    for (n, (lo, hi, tri, index)) in ordered.iter().enumerate() {
        active.retain(|&j| ordered[j].1.x > lo.x);
        for &j in &active {
            let (min, max, other, id) = &ordered[j];
            if min.y < hi.y && max.y > lo.y && overlaps(tri, other) {
                used_at[faces[*id].0] = n;
            }
        }
        let cell = used_at
            .iter()
            .position(|&stamp| stamp != n)
            .unwrap_or(used_at.len());
        if cell == used_at.len() {
            used_at.push(usize::MAX);
        }
        faces[*index].0 = cell;
        active.push(n);
    }
    let mut cells = used_at.len();
    for (cell, flat) in &mut faces {
        if *flat {
            *cell = cells;
            cells += 1;
        }
    }
    ChartPlan {
        faces,
        cells: cells.max(1),
        terrain,
    }
}

impl ChartPlan {
    fn needs_repair(&self) -> bool {
        self.cells > 1 || self.faces.iter().any(|face| face.1)
    }

    // Packing distant UV islands into f32 can collapse a small face even
    // when its original area was nonzero. Give those faces private cells,
    // then repack both LODs with their final shared atlas dimensions.
    fn isolate_collapsed(&mut self, mesh: &MeshBlob, chart: &Repair) -> bool {
        let before = self.cells;
        for (face, assignment) in mesh.indices.as_chunks::<3>().0.iter().zip(&mut self.faces) {
            let [a, b, c] = face.map(|i| Vec2::from(chart.uv[i as usize]).as_dvec2());
            if (b - a).perp_dot(c - a) != 0. || assignment.1 {
                continue;
            }
            let [p, q, r] = face.map(|i| mesh.vertices[i as usize].position);
            if p != q && q != r && r != p {
                *assignment = (self.cells, true);
                self.cells += 1;
            }
        }
        before != self.cells
    }
}

/// Keep the authored coordinates together within each nonoverlapping layer.
/// A vertex is split only at a chart boundary, retaining all material attributes.
fn atlas(
    m: &MeshBlob,
    plan: &ChartPlan,
    start: usize,
    side: u32,
) -> Result<(MeshBlob, Repair), Error> {
    let mut bounds = vec![
        (
            glam::DVec2::splat(f64::INFINITY),
            glam::DVec2::splat(f64::NEG_INFINITY)
        );
        plan.cells
    ];
    let faces = m.indices.as_chunks::<3>().0;
    for (face, &(cell, flat)) in faces.iter().zip(&plan.faces) {
        if !flat {
            for &v in face {
                let uv = coordinates(m.vertices[v as usize], plan.terrain);
                bounds[cell].0 = bounds[cell].0.min(uv);
                bounds[cell].1 = bounds[cell].1.max(uv);
            }
        }
    }
    let mut mesh = MeshBlob {
        vertices: Vec::new(),
        indices: Vec::with_capacity(m.indices.len()),
    };
    let mut uv = Vec::new();
    let mut remap = HashMap::new();
    for (face, &(cell, flat)) in faces.iter().zip(&plan.faces) {
        let n = u32::try_from(start + cell)?;
        let origin = glam::DVec2::new((n % side) as f64, (n / side) as f64);
        for (&i, corner) in face.iter().zip([[0., 0.], [1., 0.], [0., 1.]]) {
            let key = (cell, i);
            let dest = if let Some(&index) = remap.get(&key) {
                index
            } else {
                let v = m.vertices[i as usize];
                let (lo, hi) = bounds[cell];
                let local = if flat {
                    glam::DVec2::from(corner)
                } else {
                    (coordinates(v, plan.terrain) - lo)
                        / (hi - lo).max(glam::DVec2::splat(f64::MIN_POSITIVE))
                };
                let index = u32::try_from(mesh.vertices.len())?;
                mesh.vertices.push(v);
                uv.push(
                    ((origin + 0.125 + local * 0.75) / f64::from(side))
                        .as_vec2()
                        .to_array(),
                );
                remap.insert(key, index);
                index
            };
            mesh.indices.push(dest);
        }
    }
    Ok((
        mesh,
        Repair {
            uv,
            minimum: [side * 8; 2],
            density: None,
            metric_stats: MetricChartStats::default(),
        },
    ))
}
// Use the steepest participating triangle to keep a continuous XZ atlas at
// the requested surface-area density. The placement metric has already made
// local XZ a scaled version of world XZ for heightfields. Base the size on the
// same high + reduced bounds that normalize the shared UV stream.
pub(super) fn terrain_extent(
    high: &MeshBlob,
    low: Option<&MeshBlob>,
    density: f64,
) -> Option<[u32; 2]> {
    let mut correction = 1_f64;
    let mut lo = glam::DVec2::splat(f64::INFINITY);
    let mut hi = glam::DVec2::splat(f64::NEG_INFINITY);
    for mesh in std::iter::once(high).chain(low) {
        for v in &mesh.vertices {
            let p = glam::dvec2(f64::from(v.position[0]), f64::from(v.position[2]));
            lo = lo.min(p);
            hi = hi.max(p);
        }
        for face in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = face.map(|i| Vec3::from(mesh.vertices[i as usize].position).as_dvec3());
            let normal = (b - a).cross(c - a);
            if normal == glam::DVec3::ZERO {
                continue;
            }
            if normal.y == 0. {
                return None;
            }
            correction = correction.max((normal.length() / normal.y.abs()).sqrt());
        }
    }
    let span = (hi - lo) * (density * correction);
    (span.max_element() <= 2046.).then(|| span.to_array().map(|n| n.ceil().max(4.) as u32))
}

pub(super) struct Projection {
    lo: Vec2,
    span: Vec2,
    terrain: bool,
}

impl Projection {
    pub(super) fn new(high: &MeshBlob, low: Option<&MeshBlob>, terrain: bool) -> Self {
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = Vec2::splat(f32::NEG_INFINITY);
        for v in std::iter::once(high)
            .chain(low)
            .flat_map(|mesh| &mesh.vertices)
        {
            let uv = coordinates(*v, terrain).as_vec2();
            lo = lo.min(uv);
            hi = hi.max(uv);
        }
        Self {
            lo,
            span: (hi - lo).max(Vec2::splat(f32::MIN_POSITIVE)),
            terrain,
        }
    }

    pub(super) fn uv(&self, v: &sashiko_asset::MeshVertex) -> [f32; 2] {
        ((coordinates(*v, self.terrain).as_vec2() - self.lo) / self.span).to_array()
    }

    fn fits(&self, mesh: &MeshBlob) -> bool {
        !plan_with(mesh, self.terrain, |v| Vec2::from(self.uv(&v)).as_dvec2()).needs_repair()
    }
}

// Final world-space positions and the normalized UV stream are both f32.
// Translation can round a thin triangle differently in two placements of
// the same mesh. A face's UV area is multiplied by width * height, so a
// single maximum specifies the minimum product across both LODs.
pub(super) fn required_area(
    indices: &[u32],
    position: impl Fn(u32) -> [f32; 3],
    uv: impl Fn(u32) -> [f32; 2],
    density: f64,
) -> f64 {
    let mut maximum = 0_f64;
    for face in indices.as_chunks::<3>().0 {
        let [a, b, c] = face.map(|i| Vec3::from(position(i)).as_dvec3());
        let world = (b - a).cross(c - a).length();
        if world > 0. {
            let [u, v, w] = face.map(|i| Vec2::from(uv(i)).as_dvec2());
            maximum = maximum.max(world / (v - u).perp_dot(w - u).abs());
        }
    }
    maximum * density * density
}

const LIMIT: u32 = 2046;

pub(super) fn fit_extent(base: [u32; 2], area: f64) -> Option<[u32; 2]> {
    if base.iter().any(|&n| n == 0 || n > LIMIT) || area > f64::from(LIMIT * LIMIT) {
        return None;
    }
    let product = f64::from(base[0] * base[1]);
    if product >= area {
        return Some(base);
    }
    let ratio = (area / product).sqrt();
    let major = usize::from(base[1] > base[0]);
    let mut result = base;
    result[major] = ((f64::from(base[major]) * ratio).ceil() as u32).min(LIMIT);
    result[1 - major] = base[1 - major].max((area / f64::from(result[major])).ceil() as u32);
    Some(result)
}

pub(super) fn prepare(
    scene: &mut ScenePackage,
    ground: &HashSet<usize>,
    probe_primitives: &[usize],
    metrics: &placement_metrics::Metrics,
    dir: &Path,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<(HashMap<Digest, Repair>, Vec<usize>), Error> {
    let store = &ObjectStore::new(dir);
    let mut generated = HashMap::new();
    let mut replaced = HashMap::new();
    let mut placed = HashMap::<usize, Vec<usize>>::new();
    let mut max_density = HashMap::<Digest, f64>::new();
    let mut world_instances = vec![None; scene.placements.len()];
    let mut metric_scales = metrics.reference.clone();
    let mut chart_sources: Vec<_> = (0..scene.placements.len()).collect();
    for (id, p) in scene.placements.iter().enumerate() {
        placed.entry(p.primitive).or_default().push(id);
        if let Some(scale) = metrics.placements[id] {
            world_instances[id] = Some((
                transform(p.transform)?,
                metrics.world_density[id].ok_or("missing metric world density")?,
            ));
            let maximum = max_density
                .entry(scene.primitives[p.primitive].mesh.hash)
                .or_insert(scale);
            *maximum = maximum.max(scale);
        }
    }
    let mut lods: HashMap<_, _> = scene
        .mesh_lods
        .iter()
        .map(|l| (l.source.hash, (l.reduced, l.min_pixels)))
        .collect();
    // Shared geometry must have one chart layout even when used with both kinds of material.
    let mut thin_sheets = HashSet::new();
    for primitive in &scene.primitives {
        if metric_scales.contains_key(&primitive.mesh.hash)
            && store
                .load(&primitive.material)?
                .material()?
                .factors
                .double_sided
        {
            thin_sheets.insert(primitive.mesh.hash);
        }
    }
    // Overflow children are appended and processed by the same packing path.
    for i in 0.. {
        let Some(p) = scene.primitives.get(i) else {
            break;
        };
        if !placed.contains_key(&i)
            || probe_primitives.contains(&i)
            || store.load(&p.material)?.material()?.factors.alpha_mode != AlphaMode::Opaque
        {
            continue;
        }
        let original = p.mesh;
        let terrain = ground.contains(&i);
        let scale = metric_scales.get(&original.hash).copied();
        // World-space rounding at different placement translations can require
        // different rectangle areas even when the normalized mesh is shared.
        if scale.is_none()
            && let Some(&r) = replaced.get(&(original.hash, terrain))
        {
            scene.primitives[i].mesh = r;
            continue;
        }
        let high = mesh(store, cache, original)?;
        let low = lods
            .get(&original.hash)
            .map(|(r, _)| mesh(store, cache, *r))
            .transpose()?;
        let fits_world = |mesh: &MeshBlob, uv: &dyn Fn(u32) -> [f32; 2]| {
            placed[&i].iter().all(|&id| {
                let (t, density) = world_instances[chart_sources[id]]
                    .expect("metric receiver has a world density");
                required_area(
                    &mesh.indices,
                    |v| t.transform_point(mesh.vertices[v as usize].position),
                    uv,
                    density,
                ) <= f64::from(LIMIT * LIMIT)
            })
        };
        // A single-valued terrain tile already has continuous metric XZ coordinates
        // and shared filtering gutters. Folded terrain needs an unwrap as usual.
        if terrain
            && scale.is_some()
            && terrain_extent(&high, low.as_deref(), max_density[&original.hash]).is_some()
            && {
                let projection = Projection::new(&high, low.as_deref(), true);
                std::iter::once(high.as_ref())
                    .chain(low.as_deref())
                    .all(|m| {
                        projection.fits(m)
                            && fits_world(m, &|v| projection.uv(&m.vertices[v as usize]))
                    })
            }
        {
            replaced.insert((original.hash, terrain), original);
            continue;
        }
        let ((m, chart), reduced) = if let Some(scale) = scale {
            let thin = thin_sheets.contains(&original.hash);
            let maximum = max_density[&original.hash];
            let packed = metric::pack(&high, low.as_deref(), scale, thin);
            match packed {
                Err(e) if !e.is::<PageOverflow>() => {
                    return Err(format!("metric charts for primitive {i}: {e}").into());
                }
                Ok(pair)
                    if pair
                        .0
                        .1
                        .minimum
                        .iter()
                        .all(|&n| (f64::from(n) * (maximum / scale)).ceil() <= 2046.)
                        && std::iter::once(&pair.0)
                            .chain(pair.1.as_ref())
                            .all(|(m, repair)| fits_world(m, &|v| repair.uv[v as usize])) =>
                {
                    pair
                }
                _ => {
                    let shadows = scene
                        .virtual_shadow_meshes
                        .get(&original.hash)
                        .map_or(&[][..], Vec::as_slice);
                    let reduced = low.as_deref().map(|m| (m, lods[&original.hash].1));
                    let parts = split::partition(&high, reduced, shadows, dir, cache, preview)
                        .map_err(|e| {
                            format!("cannot split metric primitive {i} at {scale} texels/m: {e}")
                        })?;
                    for part in &parts {
                        metric_scales.insert(part.mesh.hash, scale);
                        max_density.insert(part.mesh.hash, maximum);
                        if thin {
                            thin_sheets.insert(part.mesh.hash);
                        }
                        if let Some(lod) = part.lod {
                            lods.insert(part.mesh.hash, lod);
                        }
                    }
                    if low.is_some() {
                        for &id in &placed[&i] {
                            let p = &mut scene.placements[id];
                            if p.lod_world_bounds.is_none() {
                                p.lod_world_bounds = Some(lod_bounds(p, &high)?);
                            }
                        }
                    }
                    split::append(scene, i, parts, &mut chart_sources, &mut placed)?;
                    continue;
                }
            }
        } else {
            let mut high_plan = plan(&high, terrain);
            let mut low_plan = low.as_ref().map(|m| plan(m, terrain));
            if !high_plan.needs_repair() && !low_plan.as_ref().is_some_and(ChartPlan::needs_repair)
            {
                replaced.insert((original.hash, terrain), original);
                continue;
            }
            loop {
                let base = high_plan.cells;
                let count = base + low_plan.as_ref().map_or(0, |p| p.cells);
                let side =
                    u32::try_from(count.isqrt() + usize::from(count.isqrt().pow(2) != count))?;
                if side > 2046 / 8 {
                    return Err(format!("primitive {i} needs a non-overlapping UV unwrap before baking ({count} chart cells)").into());
                }
                let full = atlas(&high, &high_plan, 0, side)?;
                let mut retry = high_plan.isolate_collapsed(&full.0, &full.1);
                let reduced = if let Some((alt, layout)) = low.as_ref().zip(low_plan.as_mut()) {
                    let result = atlas(alt, layout, base, side)?;
                    retry |= layout.isolate_collapsed(&result.0, &result.1);
                    Some(result)
                } else {
                    None
                };
                if !retry {
                    break (full, reduced);
                }
            }
        };
        let r = tiles::save_mesh(m, dir, cache, preview)?;
        if let Some((m, small)) = reduced {
            let rr = tiles::save_mesh(m, dir, cache, preview)?;
            if rr == r {
                return Err("ambiguous generated LOD chart".into());
            }
            register(&mut generated, rr.hash, small)?;
            let threshold = lods[&original.hash].1;
            if let Some(existing) = scene.mesh_lods.iter_mut().find(|l| l.source == r) {
                if r == original {
                    existing.reduced = rr;
                } else if existing.reduced != rr {
                    return Err("shared mesh has incompatible generated LODs".into());
                }
                existing.min_pixels = existing.min_pixels.min(threshold);
            } else {
                scene.mesh_lods.push(sashiko_asset::scene::MeshLod {
                    source: r,
                    reduced: rr,
                    min_pixels: threshold,
                });
            }
        }
        if let Some(pieces) = scene.virtual_shadow_meshes.get(&original.hash).cloned() {
            scene.virtual_shadow_meshes.insert(r.hash, pieces);
        }
        register(&mut generated, r.hash, chart)?;
        replaced.insert((original.hash, terrain), r);
        scene.primitives[i].mesh = r;
    }
    let sources: HashSet<_> = scene.primitives.iter().map(|p| p.mesh.hash).collect();
    scene.mesh_lods.retain(|l| sources.contains(&l.source.hash));
    scene
        .virtual_shadow_meshes
        .retain(|id, _| sources.contains(id));
    Ok((generated, chart_sources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_asset::MeshVertex;

    #[test]
    fn terrain_checks_the_rounded_uv_stream_that_is_published() {
        let mesh = MeshBlob {
            vertices: [
                [247.63948, 446.34436],
                [285.62268, 461.23175],
                [267.33472, 398.42395],
                [326.22247, 477.1447],
                [-570.3385, -1192.7445],
                [1137.9187, 990.8758],
            ]
            .map(|[x, z]| MeshVertex {
                position: [x, 0., z],
                ..Default::default()
            })
            .to_vec(),
            indices: vec![0, 1, 2, 3, 1, 0],
        };
        assert!(!plan(&mesh, true).needs_repair());
        assert!(!Projection::new(&mesh, None, true).fits(&mesh));
    }

    #[test]
    fn final_extent_corrects_rounded_world_area_with_a_saturated_axis() {
        let world = [[0., 0., 0.], [2.001, 0., 0.], [0., 1023., 0.]];
        let uv = [[0., 0.], [1., 0.], [0., 1.]];
        let area = required_area(&[0, 1, 2], |i| world[i as usize], |i| uv[i as usize], 2.);
        assert_eq!(fit_extent([4, 2046], area), Some([5, 2046]));
        assert_eq!(fit_extent([2046, 2046], 2046_f64.powi(2) + 1.), None);
    }

    #[test]
    fn heightfield_extent_accounts_for_surface_slope_and_both_lods() {
        let high = MeshBlob {
            vertices: [[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]]
                .map(|position| MeshVertex {
                    position,
                    ..Default::default()
                })
                .to_vec(),
            indices: vec![0, 1, 2],
        };
        let mut low = high.clone();
        low.vertices[2].position = [0., 3., 4.];
        // The reduced surface spans 4m horizontally, 5m along the slope.
        assert_eq!(terrain_extent(&high, Some(&low), 32.), Some([36, 144]));
        assert!(terrain_extent(&high, Some(&low), 500.).is_none());
        low.vertices[2].position = [0., 3., 0.];
        assert!(terrain_extent(&high, Some(&low), 32.).is_none());
    }

    #[test]
    fn repair_overlapping_islands_but_preserve_shared_edges_and_vertices() {
        let island = [[0., 0.], [1., 0.], [0., 1.]];
        for (other, collision) in [
            ([[0., 1.], [1., 0.], [1., 1.]], false),
            ([[1., 0.], [2., 0.], [1., 1.]], false),
            ([[0.2, 0.2], [0.2, 0.4], [0.4, 0.2]], true),
            ([[0.3, -0.1], [1.3, -0.1], [0.3, 0.9]], true),
            (island, true),
        ] {
            let vertices = [island, other]
                .into_iter()
                .enumerate()
                .flat_map(|(i, tri)| {
                    tri.map(|uv| MeshVertex {
                        uv,
                        position: [uv[0] + 4. * i as f32, 0., uv[1]],
                        ..Default::default()
                    })
                })
                .collect();
            let mesh = MeshBlob {
                vertices,
                indices: (0..6).collect(),
            };
            assert_eq!(plan(&mesh, false).needs_repair(), collision);
            assert!(!plan(&mesh, true).needs_repair());
            if collision {
                let (mut repaired, chart) = atlas(&mesh, &plan(&mesh, false), 0, 2).unwrap();
                for (v, uv) in repaired.vertices.iter_mut().zip(chart.uv) {
                    v.uv = uv;
                }
                assert!(!plan(&repaired, false).needs_repair());
            }
        }
    }

    #[test]
    fn packing_preserves_small_faces_beside_large_uv_coordinates() {
        let mut mesh = MeshBlob {
            vertices: Vec::new(),
            indices: (0..9).collect(),
        };
        let unit = [[0., 0.], [1., 0.], [0., 1.]];
        let distant = [[1e10, 0.], [2e10, 0.], [1e10, 1e10]];
        for (layer, uvs) in [unit, unit, distant].into_iter().enumerate() {
            for ([x, y], uv) in unit.into_iter().zip(uvs) {
                mesh.vertices.push(MeshVertex {
                    position: [x, y, layer as f32],
                    uv,
                    ..Default::default()
                });
            }
        }
        let mut layout = plan(&mesh, false);
        assert!(layout.needs_repair());
        let (packed, chart) = atlas(&mesh, &layout, 0, 2).unwrap();
        assert!(layout.isolate_collapsed(&packed, &chart));
        let (packed, chart) = atlas(&mesh, &layout, 0, 2).unwrap();
        assert!(!layout.isolate_collapsed(&packed, &chart));
        for face in packed.indices.as_chunks::<3>().0 {
            let [a, b, c] = face.map(|i| Vec2::from(chart.uv[i as usize]));
            assert_ne!((b - a).perp_dot(c - a), 0.);
        }
    }

    #[test]
    fn repair_folded_terrain_and_flat_material_uvs() {
        let mut mesh = MeshBlob {
            vertices: vec![],
            indices: (0..6).collect(),
        };
        for height in [0., 1.] {
            for [x, z] in [[0., 0.], [1., 0.], [0., 1.]] {
                mesh.vertices.push(MeshVertex {
                    position: [x, height, z],
                    ..Default::default()
                });
            }
        }
        for terrain in [false, true] {
            let layout = plan(&mesh, terrain);
            assert_eq!(layout.cells, 2);
            let (mut result, repair) = atlas(&mesh, &layout, 0, 2).unwrap();
            for (v, uv) in result.vertices.iter_mut().zip(repair.uv) {
                v.uv = uv;
            }
            assert!(!plan(&result, false).needs_repair());
        }
    }
}
