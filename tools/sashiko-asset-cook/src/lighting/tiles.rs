use super::*;
use sashiko_asset::{
    MeshVertex,
    scene::{MeshLod, Placement},
};

type Cells = BTreeMap<(i32, i32), MeshBlob>;
pub(super) type TileGroups = BTreeMap<(usize, i32, i32), usize>;
fn interpolate(a: MeshVertex, b: MeshVertex, axis: usize, edge: f32) -> MeshVertex {
    // Consistent endpoint order makes the two halves of a shared edge agree.
    if a.position[axis] > b.position[axis] {
        return interpolate(b, a, axis, edge);
    }
    let t = (f64::from(edge) - f64::from(a.position[axis]))
        / (f64::from(b.position[axis]) - f64::from(a.position[axis]));
    let mix = |a: f32, b: f32| (f64::from(a) + (f64::from(b) - f64::from(a)) * t) as f32;
    let mut p = MeshVertex {
        position: std::array::from_fn(|i| mix(a.position[i], b.position[i])),
        normal: std::array::from_fn(|i| mix(a.normal[i], b.normal[i])),
        tangent: std::array::from_fn(|i| mix(a.tangent[i], b.tangent[i])),
        uv: std::array::from_fn(|i| mix(a.uv[i], b.uv[i])),
    };
    p.position[axis] = edge;
    p
}
pub(super) fn clip(poly: &[MeshVertex], axis: usize, edge: f32, lower: bool) -> Vec<MeshVertex> {
    let mut result = Vec::new();
    let Some(&last) = poly.last() else {
        return result;
    };
    let mut prev = last;
    let inside = |v: MeshVertex| {
        if lower {
            v.position[axis] >= edge
        } else {
            v.position[axis] <= edge
        }
    };
    for &v in poly {
        if inside(v) != inside(prev) {
            result.push(interpolate(prev, v, axis, edge));
        }
        if inside(v) {
            result.push(v);
        }
        prev = v;
    }
    result
}
fn partition(mesh: &MeshBlob, columns: [[f32; 4]; 4], step: f32) -> Result<Cells, Error> {
    let t = transform(columns)?;
    let order = if t.mirrored() { [0, 2, 1] } else { [0, 1, 2] };
    let parity = if t.mirrored() { -1. } else { 1. };
    let linear = glam::Mat3::from_mat4(glam::Mat4::from_cols_array_2d(&columns));
    let mut cells = Cells::new();
    let mut vertices = HashMap::<(i32, i32, [u32; 12]), u32>::new();
    for face in mesh.indices.as_chunks::<3>().0.iter() {
        let tri = order.map(|j| {
            let mut v = mesh.vertices[face[j] as usize];
            v.position = t.transform_point(v.position);
            v.normal = Vec3::from(t.transform_normal(v.normal))
                .normalize_or_zero()
                .to_array();
            let tangent =
                (linear * Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2])).normalize_or_zero();
            v.tangent = [tangent.x, tangent.y, tangent.z, v.tangent[3] * parity];
            v
        });
        let (lo, hi) = bounds(tri.iter().map(|v| Vec3::from(v.position)));
        let grid = |p: f32| -> Result<i32, Error> {
            let n = (f64::from(p) / f64::from(step)).floor();
            if n.abs() > f64::from(i32::MAX - 1) {
                return Err("terrain grid exceeds coordinate range".into());
            }
            Ok(n as i32)
        };
        let (x0, x1, z0, z1) = (grid(lo.x)?, grid(hi.x)?, grid(lo.z)?, grid(hi.z)?);
        for x in x0..=x1 {
            for z in z0..=z1 {
                let mut poly = tri.to_vec();
                for (axis, index) in [(0, x), (2, z)] {
                    poly = clip(&poly, axis, index as f32 * step, true);
                    poly = clip(&poly, axis, (index + 1) as f32 * step, false);
                }
                for i in 2..poly.len() {
                    let vs = [poly[0], poly[i - 1], poly[i]];
                    let [a, b, c] = vs.map(|v| Vec3::from(v.position));
                    if (b - a).cross(c - a).length_squared() == 0. {
                        continue;
                    }
                    let m = cells.entry((x, z)).or_insert_with(|| MeshBlob {
                        vertices: Vec::new(),
                        indices: Vec::new(),
                    });
                    for v in vs {
                        let key = [
                            v.position[0],
                            v.position[1],
                            v.position[2],
                            v.normal[0],
                            v.normal[1],
                            v.normal[2],
                            v.tangent[0],
                            v.tangent[1],
                            v.tangent[2],
                            v.tangent[3],
                            v.uv[0],
                            v.uv[1],
                        ]
                        .map(f32::to_bits);
                        let next = u32::try_from(m.vertices.len())?;
                        let index = *vertices.entry((x, z, key)).or_insert_with(|| {
                            m.vertices.push(v);
                            next
                        });
                        m.indices.push(index);
                    }
                }
            }
        }
    }
    Ok(cells)
}
pub(super) fn save_mesh(
    m: MeshBlob,
    dir: &Path,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<BlobRef, Error> {
    let data = m.encode()?;
    let r = if preview {
        BlobRef::of(&data)
    } else {
        object(dir, &data)?
    };
    cache.insert(r.hash, Arc::new(m));
    Ok(r)
}
pub(super) fn prepare(
    scene: &mut ScenePackage,
    settings: &Settings,
    dir: &Path,
    store: &ObjectStore,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<(HashSet<usize>, TileGroups), Error> {
    let mut terrain: HashSet<_> = settings.terrain_primitives.iter().copied().collect();
    let mut groups = BTreeMap::new();
    let mut classified = HashSet::new();
    let mut probes: HashSet<_> = settings.probe_primitives.iter().copied().collect();
    for (i, prim) in scene.primitives.iter().enumerate() {
        if store.load(&prim.material)?.material()?.factors.alpha_mode != AlphaMode::Opaque {
            probes.insert(i);
        }
    }
    for id in 0..scene.placements.len() {
        let p = &scene.placements[id];
        let orig = p.primitive;
        if probes.contains(&orig) {
            continue;
        }
        let prim = scene.primitives[orig].clone();
        let src = mesh(store, cache, prim.mesh)?;
        if classified.insert(orig)
            && !terrain.contains(&orig)
            && src.vertices.iter().all(|v| v.normal[1] > 0.7)
        {
            terrain.insert(orig);
        }
        if !terrain.contains(&orig) {
            continue;
        }
        let t = transform(p.transform)?;
        let (lo, hi) = bounds(
            src.vertices
                .iter()
                .map(|v| t.transform_point(v.position).into()),
        );
        let scale = settings
            .volumes
            .iter()
            .filter(|v| v.touches(lo, hi))
            .fold(1.0_f32, |value, v| value.max(v.multiplier));
        let density = settings.texels_per_metre.unwrap_or(16.) * scale;
        let step = settings.tile_metres.unwrap_or(16.).min(2045. / density);
        let span = (hi.x - lo.x).max(hi.z - lo.z);
        if span * density <= 2046.
            && (span <= step
                || !(settings.metric_charts && settings.terrain_primitives.contains(&orig))
                    && !settings.volumes.iter().any(|v| {
                        v.touches(lo, hi)
                            && !(Vec3::from(v.min).cmple(lo).all()
                                && Vec3::from(v.max).cmpge(hi).all())
                    }))
        {
            continue;
        }
        let matrix = p.transform;
        let high = partition(&src, matrix, step)?;
        let lod = scene
            .mesh_lods
            .iter()
            .find(|l| l.source == prim.mesh)
            .map(|l| (l.reduced, l.min_pixels));
        let lod_world_bounds = lod.map(|_| lod_bounds(p, &src)).transpose()?;
        let mut low = if let Some((r, _)) = lod {
            partition(mesh(store, cache, r)?.as_ref(), matrix, step)?
        } else {
            Cells::new()
        };
        if low.keys().any(|k| !high.contains_key(k)) {
            return Err(
                format!("terrain {orig}: reduced LOD extends beyond its source tiles").into(),
            );
        }
        for (index, (key, m)) in high.into_iter().enumerate() {
            let r = save_mesh(m, dir, cache, preview)?;
            if let Some(l) = low.remove(&key) {
                let small = save_mesh(l, dir, cache, preview)?;
                if r != small {
                    let threshold = lod.unwrap().1;
                    if let Some(existing) = scene.mesh_lods.iter_mut().find(|l| l.source == r) {
                        if existing.reduced != small {
                            return Err(format!(
                                "terrain {orig}: shared tile has incompatible LODs"
                            )
                            .into());
                        }
                        existing.min_pixels = existing.min_pixels.min(threshold);
                    } else {
                        scene.mesh_lods.push(MeshLod {
                            source: r,
                            reduced: small,
                            min_pixels: threshold,
                        });
                    }
                }
            }
            let mut tile = prim.clone();
            tile.mesh = r;
            let tile_id = scene.primitives.len();
            scene.primitives.push(tile);
            if let Some(physical) = &mut scene.physical {
                physical.surfaces.push(physical.surfaces[orig].clone());
            }
            terrain.insert(tile_id);
            groups.insert(
                (id, key.0, key.1),
                if index == 0 {
                    id
                } else {
                    scene.placements.len()
                },
            );
            let place = Placement {
                lod_world_bounds,
                primitive: tile_id,
                lightmap: None,
                transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
            };
            if index == 0 {
                scene.placements[id] = place
            } else {
                scene.placements.push(place)
            }
        }
    }
    Ok((terrain, groups))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_tiles_preserve_front_faces_and_material_uvs_at_shared_edges() -> Result<(), Error> {
        let vertices = [[0., 0.], [0., 2.], [2., 0.]].map(|uv| MeshVertex {
            position: [uv[0], 0., uv[1]],
            normal: [0., 1., 0.],
            tangent: [1., 0., 0., 1.],
            uv,
        });
        let source = MeshBlob {
            vertices: vertices.to_vec(),
            indices: vec![0, 1, 2],
        };
        let cells = partition(
            &source,
            glam::Mat4::from_scale(Vec3::new(-1., 1., 1.)).to_cols_array_2d(),
            1.,
        )?;
        let mut area = 0.;
        for tile in cells.values() {
            for face in tile.indices.as_chunks::<3>().0 {
                let [a, b, c] = face.map(|i| Vec3::from(tile.vertices[i as usize].position));
                let normal = (b - a).cross(c - a);
                assert!(normal.y > 0.);
                area += normal.y * 0.5;
            }
            for v in &tile.vertices {
                assert_eq!(v.uv, [-v.position[0], v.position[2]]);
                assert_eq!(v.tangent, [-1., 0., 0., -1.]);
            }
        }
        assert_eq!(area, 2.);
        Ok(())
    }
}
