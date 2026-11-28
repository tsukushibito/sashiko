use super::*;
use sashiko_asset::MeshVertex;

#[derive(PartialEq)]
pub(super) struct Repair {
    pub uv: Vec<[f32; 2]>,
    pub minimum: u32,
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

fn flat_uv(m: &MeshBlob) -> bool {
    let mut occupied = HashMap::new();
    for face in m.indices.as_chunks::<3>().0 {
        let vs = face.map(|i| m.vertices[i as usize]);
        let [p, q, r] = vs.map(|v| Vec3::from(v.position).as_dvec3());
        if (q - p).cross(r - p).length_squared() == 0. {
            continue;
        }
        let [a, b, c] = vs.map(|v| Vec2::from(v.uv).as_dvec2());
        if (b - a).perp_dot(c - a) == 0. {
            return true;
        }
        // A common tiled material maps opposite sides of a box to the same triangle.
        let mut keys = vs.map(|v| v.uv.map(f32::to_bits));
        keys.sort();
        let mut ps = vs.map(|v| v.position.map(f32::to_bits));
        ps.sort();
        if occupied.insert(keys, ps).is_some_and(|old| old != ps) {
            return true;
        }
    }
    false
}

/// Give meshes without usable authored UVs independent, padded triangle charts.
/// Both LODs occupy separate cells in the same placement rectangle.
fn atlas(m: &MeshBlob, start: usize, side: u32) -> Result<(MeshBlob, Repair), Error> {
    let mut mesh = MeshBlob {
        vertices: Vec::with_capacity(m.indices.len()),
        indices: Vec::with_capacity(m.indices.len()),
    };
    let mut uv = Vec::with_capacity(m.indices.len());
    for (j, face) in m.indices.as_chunks::<3>().0.iter().enumerate() {
        let n = u32::try_from(start + j)?;
        for (&i, [u, v]) in face.iter().zip([[0.25, 0.25], [0.75, 0.25], [0.25, 0.75]]) {
            let vertex: MeshVertex = m.vertices[i as usize];
            mesh.indices.push(u32::try_from(mesh.vertices.len())?);
            mesh.vertices.push(vertex);
            uv.push([
                ((n % side) as f32 + u) / side as f32,
                ((n / side) as f32 + v) / side as f32,
            ]);
        }
    }
    Ok((
        mesh,
        Repair {
            uv,
            minimum: side * 8,
        },
    ))
}
pub(super) fn prepare(
    scene: &mut ScenePackage,
    ground: &HashSet<usize>,
    config: &Settings,
    dir: &Path,
    store: &ObjectStore,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<HashMap<Digest, Repair>, Error> {
    let mut generated = HashMap::new();
    let mut replaced = HashMap::new();
    let lods: HashMap<_, _> = scene
        .mesh_lods
        .iter()
        .map(|l| (l.source.hash, (l.reduced, l.min_pixels)))
        .collect();
    for (i, p) in scene.primitives.iter_mut().enumerate() {
        if ground.contains(&i)
            || config.probe_primitives.contains(&i)
            || store.load(&p.material)?.material()?.factors.alpha_mode != AlphaMode::Opaque
        {
            continue;
        }
        let original = p.mesh;
        if let Some(&r) = replaced.get(&original.hash) {
            p.mesh = r;
            continue;
        }
        let high = mesh(store, cache, original)?;
        let low = lods
            .get(&original.hash)
            .map(|(r, _)| mesh(store, cache, *r))
            .transpose()?;
        if !flat_uv(&high) && !low.as_ref().is_some_and(|m| flat_uv(m)) {
            continue;
        }
        let base = high.indices.len() / 3;
        let count = base + low.as_ref().map_or(0, |m| m.indices.len() / 3);
        let side = u32::try_from(count.isqrt() + usize::from(count.isqrt().pow(2) != count))?;
        if side > 2046 / 8 {
            return Err(format!("primitive {i} needs a non-overlapping UV unwrap before baking ({count} triangle charts)").into());
        }
        let (m, chart) = atlas(&high, 0, side)?;
        let r = tiles::save_mesh(m, dir, cache, preview)?;
        if let Some(alt) = low {
            let (m, small) = atlas(&alt, base, side)?;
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
        replaced.insert(original.hash, r);
        p.mesh = r;
    }
    let sources: HashSet<_> = scene.primitives.iter().map(|p| p.mesh.hash).collect();
    scene.mesh_lods.retain(|l| sources.contains(&l.source.hash));
    scene
        .virtual_shadow_meshes
        .retain(|id, _| sources.contains(id));
    Ok(generated)
}
