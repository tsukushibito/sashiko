use super::*;
use glam::{DVec2, DVec3};

// Resolve crossings introduced when an almost-touching edge is rounded to
// stored normalized f32 UV. Inter-island interiors have disjoint padded
// silhouettes, so only faces within the same island can intersect here.
pub(super) fn verify(
    islands: &mut Vec<Island>,
    placements: &[packing::Placement],
    size: [u32; 2],
    high: &MeshBlob,
    low: Option<&MeshBlob>,
    density: f64,
) -> Result<bool, Error> {
    let extent = DVec2::from(size.map(f64::from));
    let mut separate = Vec::new();
    let mut changed = false;
    for (island, &placement) in islands.iter_mut().zip(placements) {
        let source = if island.level == 0 {
            high
        } else {
            low.unwrap()
        };
        let mut polygons = Vec::with_capacity(island.faces.len());
        let mut enlarge = 1.0_f64;
        for &(id, tri) in &island.faces {
            let uv = tri.map(|p| {
                (placement.map(p, island.size) / extent)
                    .as_vec2()
                    .as_dvec2()
            });
            let origin = uv[0];
            let [u, v] = [uv[1], uv[2]].map(|p| (p - origin) * extent);
            let area = u.perp_dot(v).abs();
            let [a, b, c] = source.indices.as_chunks::<3>().0[id]
                .map(|i| DVec3::from(source.vertices[i as usize].position.map(f64::from)));
            let wanted = (b - a).cross(c - a).length() * density * density;
            if area < wanted * (1. - 1e-6) {
                // One normalized f32 rounding per coordinate at the maximum
                // extent. Each edge error is below 0.00018 texels in length.
                let e = 0.00018;
                let margin = e * (u.length() + v.length() + e);
                let local_area = (tri[1] - tri[0]).perp_dot(tri[2] - tri[0]).abs();
                enlarge = enlarge.max((wanted / local_area).sqrt() + 2. * margin / local_area);
            }
            polygons.push((
                uv[0].min(uv[1]).min(uv[2]),
                uv[0].max(uv[1]).max(uv[2]),
                id,
                uv,
            ));
        }
        polygons.sort_unstable_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.2.cmp(&b.2)));
        let mut active = Vec::<usize>::new();
        let mut dropped = HashSet::new();
        for (i, (lo, hi, id, uv)) in polygons.iter().enumerate() {
            active.retain(|&j| polygons[j].1.x > lo.x);
            if active.iter().any(|&j| {
                let (p, q, _, other) = &polygons[j];
                p.y < hi.y && q.y > lo.y && super::super::overlaps(uv, other)
            }) {
                dropped.insert(*id);
            } else {
                active.push(i);
            }
        }
        if !dropped.is_empty() {
            for &(id, _) in &island.faces {
                if dropped.contains(&id) {
                    let triangle = MeshBlob {
                        vertices: source.indices.as_chunks::<3>().0[id]
                            .map(|i| source.vertices[i as usize])
                            .to_vec(),
                        indices: vec![0, 1, 2],
                    };
                    let mut private =
                        super::islands(&triangle, island.level, density, true)?.remove(0);
                    private.faces[0].0 = id;
                    separate.push(private);
                }
            }
            island.faces.retain(|(id, _)| !dropped.contains(id));
            changed = true;
        }
        if enlarge > 1. {
            let mut hi = DVec2::ZERO;
            for (_, uv) in &mut island.faces {
                for p in uv {
                    *p *= enlarge;
                    hi = hi.max(*p);
                }
            }
            if hi.max_element() > f64::from(LIMIT - 4) {
                return Err(PageOverflow.into());
            }
            island.size = hi.to_array().map(|x| x.ceil().max(1.) as u32 + 4);
            changed = true;
        }
    }
    islands.extend(separate);
    Ok(!changed)
}
