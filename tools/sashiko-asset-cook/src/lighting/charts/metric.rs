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
    if !config.volumes.iter().any(|v| v.metric_charts) {
        return Ok(result);
    }
    for placement in &scene.placements {
        let source = scene.primitives[placement.primitive].mesh;
        let mesh = mesh(store, cache, source)?;
        let t = transform(placement.transform)?;
        let (min, max) = bounds(
            mesh.vertices
                .iter()
                .map(|v| Vec3::from(t.transform_point(v.position))),
        );
        let Some(multiplier) = config
            .volumes
            .iter()
            .filter(|v| v.metric_charts && v.touches(min, max))
            .map(|v| v.multiplier)
            .max_by(f32::total_cmp)
        else {
            continue;
        };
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

struct Face {
    mesh: usize,
    index: usize,
    uv: [glam::DVec2; 3],
    size: [u32; 2],
}

pub(super) fn pack(
    high: &MeshBlob,
    low: Option<&MeshBlob>,
    density: f64,
) -> Result<(Chart, Option<Chart>), Error> {
    const LIMIT: u32 = 2046;
    let mut faces = Vec::new();
    let mut area = 0u64;
    let mut widest = 0;
    let mut charts = Vec::new();
    for (level, m) in std::iter::once(high).chain(low).enumerate() {
        let mut vertices = Vec::with_capacity(m.indices.len());
        for (i, ix) in m.indices.as_chunks::<3>().0.iter().enumerate() {
            let v = ix.map(|j| m.vertices[j as usize]);
            vertices.extend(v);
            let p = v.map(|v| Vec3::from(v.position).as_dvec3());
            let edges = [p[1] - p[0], p[2] - p[1], p[0] - p[2]];
            let k = (0..3)
                .max_by(|&a, &b| {
                    edges[a]
                        .length_squared()
                        .total_cmp(&edges[b].length_squared())
                })
                .unwrap();
            let edge = edges[k];
            let length = edge.length();
            let side = p[(k + 2) % 3] - p[k];
            let axis = edge.normalize_or_zero();
            let mut uv = [glam::DVec2::ZERO; 3];
            uv[(k + 1) % 3].x = (length * density).max(1.);
            uv[(k + 2) % 3] = glam::DVec2::new(
                (axis.dot(side) * density).clamp(0., uv[(k + 1) % 3].x),
                (axis.cross(side).length() * density).max(1.),
            );
            let span = [uv[(k + 1) % 3].x, uv[(k + 2) % 3].y];
            if span
                .iter()
                .any(|s| !s.is_finite() || *s > f64::from(LIMIT - 4))
            {
                return Err("metric lightmap face exceeds a page; lower the volume density".into());
            }
            let size = span.map(|s| s.ceil() as u32 + 4);
            area += u64::from(size[0]) * u64::from(size[1]);
            widest = widest.max(size[0]);
            faces.push(Face {
                mesh: level,
                index: i,
                uv,
                size,
            });
        }
        let count = u32::try_from(vertices.len())?;
        charts.push((
            MeshBlob {
                vertices,
                indices: (0..count).collect(),
            },
            Repair {
                uv: vec![[0.; 2]; count as usize],
                minimum: 0,
            },
        ));
    }
    faces.sort_by_key(|f| {
        (
            std::cmp::Reverse(f.size[1]),
            std::cmp::Reverse(f.size[0]),
            f.mesh,
            f.index,
        )
    });
    let width = widest.max((area as f64).sqrt().ceil() as u32).min(LIMIT);
    let (mut x, mut y, mut row) = (0, 0, 0);
    for face in &faces {
        if x + face.size[0] > width {
            y += row;
            x = 0;
            row = 0;
        }
        if y + face.size[1] > LIMIT {
            return Err(
                "metric lightmap charts exceed a page; lower density or split the mesh".into(),
            );
        }
        let offset = glam::DVec2::new(f64::from(x) + 1.5, f64::from(y) + 1.5);
        for (dst, uv) in charts[face.mesh].1.uv[face.index * 3..][..3]
            .iter_mut()
            .zip(face.uv)
        {
            *dst = (uv + offset).as_vec2().to_array();
        }
        x += face.size[0];
        row = row.max(face.size[1]);
    }
    let size = width.max(y + row);
    for (_, chart) in &mut charts {
        chart.minimum = size;
        for uv in &mut chart.uv {
            *uv = uv.map(|v| v / size as f32);
        }
    }
    let mut charts = charts.into_iter();
    Ok((charts.next().unwrap(), charts.next()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let ((high, a), low) = pack(&input, Some(&input), 4.).unwrap();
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
