//! Offline measurements of the UVs and world positions consumed by the rasterizer.
use super::*;
use charts::MetricChartStats;
use glam::DVec2;

#[derive(Serialize, Default)]
struct Level {
    faces: usize,
    degenerate_world_faces: usize,
    world_area_m2: f64,
    triangle_area_texels: f64,
    min_texels_per_metre: Option<f64>,
    below_target_faces: usize,
    below_target_area_m2: f64,
    charts: Option<MetricChartStats>,
}

impl Level {
    fn measure(
        vertices: &[LightmapVertex],
        indices: &[u32],
        extent: [u32; 2],
        target: f64,
        chart: Option<&charts::Repair>,
    ) -> Self {
        let mut out = Self {
            charts: chart
                .filter(|r| r.density.is_some())
                .map(|r| r.metric_stats),
            ..Default::default()
        };
        let scale = DVec2::from(extent.map(f64::from));
        for face in indices.as_chunks::<3>().0 {
            out.faces += 1;
            let v = face.map(|i| vertices[i as usize]);
            let [a, b, c] = v.map(|v| Vec3::from(v.position).as_dvec3());
            let area = (b - a).cross(c - a).length() * 0.5;
            if area == 0. {
                out.degenerate_world_faces += 1;
                continue;
            }
            let [u, v, w] = v.map(|v| Vec2::from(v.lightmap_uv).as_dvec2());
            let texels = ((v - u) * scale).perp_dot((w - u) * scale).abs() * 0.5;
            let density = (texels / area).sqrt();
            out.min_texels_per_metre =
                Some(out.min_texels_per_metre.map_or(density, |d| d.min(density)));
            out.triangle_area_texels += texels;
            out.world_area_m2 += area;
            if density < target * (1. - 1e-4) {
                out.below_target_faces += 1;
                out.below_target_area_m2 += area;
            }
        }
        out
    }
}

#[derive(Clone, Copy)]
struct Polygon {
    uv: [DVec2; 3],
    lo: DVec2,
    hi: DVec2,
    face: usize,
    level: usize,
}

#[derive(Copy, Clone, Default, Serialize)]
struct Overlaps {
    high: Option<[usize; 2]>,
    reduced: Option<[usize; 2]>,
    cross_lod: Option<[usize; 2]>,
}

// Spatially local UV triangles have short active intervals. Sweep the axis
// with the smaller total interval width so vertical strips stay inexpensive.
// Strict SAT on normalized, final f32 coordinates excludes edge-only contact.
fn overlaps(receiver: &StaticReceiver, high_indices: usize) -> Overlaps {
    let mut polygons = Vec::with_capacity(receiver.indices.len() / 3);
    for (level, indices) in [
        &receiver.indices[..high_indices],
        &receiver.indices[high_indices..],
    ]
    .into_iter()
    .enumerate()
    {
        for (face, indices) in indices.as_chunks::<3>().0.iter().enumerate() {
            let uv =
                indices.map(|i| Vec2::from(receiver.vertices[i as usize].lightmap_uv).as_dvec2());
            let [a, b, c] = uv;
            if (b - a).perp_dot(c - a) != 0. {
                polygons.push(Polygon {
                    uv,
                    lo: a.min(b).min(c),
                    hi: a.max(b).max(c),
                    face,
                    level,
                });
            }
        }
    }
    let intervals: DVec2 = polygons.iter().map(|p| p.hi - p.lo).sum();
    let axis = usize::from(intervals.y < intervals.x);
    let other = 1 - axis;
    polygons.sort_unstable_by(|a, b| {
        a.lo[axis]
            .total_cmp(&b.lo[axis])
            .then((a.level, a.face).cmp(&(b.level, b.face)))
    });
    let mut result = Overlaps::default();
    let mut active: Vec<&Polygon> = Vec::new();
    for p in &polygons {
        active.retain(|q| q.hi[axis] > p.lo[axis]);
        for q in &active {
            if q.lo[other] >= p.hi[other] || p.lo[other] >= q.hi[other] {
                continue;
            }
            let found = match (p.level, q.level) {
                (0, 0) => &mut result.high,
                (1, 1) => &mut result.reduced,
                _ => &mut result.cross_lod,
            };
            if found.is_none() && charts::overlaps(&p.uv, &q.uv) {
                *found = Some(if p.level <= q.level {
                    [p.face, q.face]
                } else {
                    [q.face, p.face]
                });
            }
        }
        active.push(p);
    }
    result
}

#[derive(Serialize)]
struct Footprint {
    placement: u32,
    target_texels_per_metre: f64,
    sides: u32,
    allocated_rect_texels: u64,
    high: Level,
    reduced: Option<Level>,
    shared_lod_uvs: bool,
    first_overlapping_faces: Overlaps,
}

#[derive(Serialize, Default)]
pub(super) struct Report {
    front_rectangles: usize,
    back_rectangles: usize,
    physical_page_texels: u64,
    allocated_rect_texels: u64,
    rect_border_texels: u64,
    // Use high LOD only when low LOD shares its projection.
    distinct_triangle_area_texels: f64,
    placements: Vec<Footprint>,
}

pub(super) fn report(
    receivers: &[StaticReceiver],
    layout: &SurfaceLayout<'_>,
    scene: &ScenePackage,
    meshes: &MeshCache,
    generated: &HashMap<Digest, charts::Repair>,
    entries: &[Entry],
    density: f32,
) -> Report {
    let lods: HashMap<_, _> = scene
        .mesh_lods
        .iter()
        .map(|l| (l.source.hash, l.reduced.hash))
        .collect();
    let mut overlaps_cache = HashMap::new();
    let mut result = Report {
        physical_page_texels: layout.texels(),
        ..Default::default()
    };
    for receiver in receivers {
        let id = receiver.placement as usize;
        let high_mesh = scene.primitives[scene.placements[id].primitive].mesh.hash;
        let low_mesh = lods.get(&high_mesh).filter(|&&h| h != high_mesh);
        let high_len = meshes[&high_mesh].indices.len();
        let target = f64::from(entries[id].multiplier) * f64::from(density);
        let measure = |indices: &[u32], hash| {
            Level::measure(
                &receiver.vertices,
                indices,
                receiver.extent,
                target,
                generated.get(hash),
            )
        };
        let high = measure(&receiver.indices[..high_len], &high_mesh);
        let reduced = low_mesh.map(|hash| measure(&receiver.indices[high_len..], hash));
        let overlap = *overlaps_cache
            .entry((high_mesh, low_mesh.copied()))
            .or_insert_with(|| overlaps(receiver, high_len));
        let sides = 1 + u32::from(receiver.double_sided);
        let [w, h] = receiver.extent.map(u64::from);
        let rect_texels = w * h * u64::from(sides);
        let shared_lod_uvs = low_mesh.is_some() && !generated.contains_key(&high_mesh);
        result.front_rectangles += 1;
        result.back_rectangles += usize::from(receiver.double_sided);
        result.allocated_rect_texels += rect_texels;
        result.rect_border_texels += ((w + 2) * (h + 2) - w * h) * u64::from(sides);
        let reduced_texels = reduced.as_ref().map_or(0., |l| l.triangle_area_texels);
        result.distinct_triangle_area_texels += f64::from(sides)
            * (high.triangle_area_texels + if shared_lod_uvs { 0. } else { reduced_texels });
        result.placements.push(Footprint {
            placement: receiver.placement,
            target_texels_per_metre: target,
            sides,
            allocated_rect_texels: rect_texels,
            high,
            reduced,
            shared_lod_uvs,
            first_overlapping_faces: overlap,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_uses_world_area_and_distinguishes_shared_edges_from_lod_overlap() {
        let vertices = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]].map(|uv| LightmapVertex {
            position: [uv[0] * 2., 0., uv[1]],
            material_uv: uv,
            lightmap_uv: uv,
            normal: [0., 1., 0.],
        });
        let receiver = StaticReceiver {
            placement: 7,
            vertices: vertices.to_vec(),
            indices: vec![0, 1, 2, 1, 3, 2, 0, 1, 2],
            extent: [64, 32],
            material: 0,
            double_sided: true,
        };
        let level = Level::measure(
            &vertices,
            &receiver.indices[..6],
            receiver.extent,
            32.,
            None,
        );
        assert_eq!(level.world_area_m2, 2.);
        assert_eq!(level.min_texels_per_metre, Some(32.));
        assert_eq!(level.below_target_faces, 0);
        let found = overlaps(&receiver, 6);
        assert!(found.high.is_none());
        assert_eq!(found.cross_lod, Some([0, 0]));
    }
}
