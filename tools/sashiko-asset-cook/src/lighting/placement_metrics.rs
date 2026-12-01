use super::*;
use glam::Mat3;
use sashiko_asset::scene::MeshLod;

// Length and angles of basis vectors determine whether one density describes
// every direction. Imported rotations carry a few ulps of rounding error.
fn uniform_scale(linear: Mat3) -> Option<f64> {
    let gram = linear.as_dmat3().transpose() * linear.as_dmat3();
    let squared = (gram.x_axis.x + gram.y_axis.y + gram.z_axis.z) / 3.;
    let residual = gram - glam::DMat3::IDENTITY * squared;
    (residual
        .to_cols_array()
        .iter()
        .all(|x| x.abs() <= 2e-6 * squared))
    .then(|| squared.sqrt())
}

fn transformed_mesh(
    reference: BlobRef,
    linear: Mat3,
    dir: &Path,
    store: &ObjectStore,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<BlobRef, Error> {
    let src = mesh(store, cache, reference)?;
    let mut result = (*src).clone();
    let normals = linear.inverse().transpose();
    let mirrored = linear.determinant() < 0.;
    for v in &mut result.vertices {
        v.position = (linear * Vec3::from(v.position)).to_array();
        v.normal = (normals * Vec3::from(v.normal))
            .normalize_or_zero()
            .to_array();
        let [x, y, z, w] = v.tangent;
        let axis = (linear * Vec3::new(x, y, z)).normalize_or_zero();
        v.tangent = axis.extend(if mirrored { -w } else { w }).to_array();
    }
    if mirrored {
        for triangle in result.indices.as_chunks_mut::<3>().0 {
            triangle.swap(1, 2);
        }
    }
    tiles::save_mesh(result, dir, cache, preview)
}

struct PlacementMetric {
    primitive: usize,
    basis: Mat3,
    residual: Mat3,
    density: f64,
}

pub(super) struct Metrics {
    pub reference: HashMap<Digest, f64>,
    pub placements: Vec<Option<f64>>,
    pub world_density: Vec<Option<f64>>,
}

// The mesh digest identifies a normalized UV stream at runtime. Similar
// placements share it within a factor of two in linear density. For a
// different metric, change the local basis and undo it in the placement;
// material coordinates, world geometry and shadow geometry follow together.
pub(super) fn prepare(
    scene: &mut ScenePackage,
    ground: &mut HashSet<usize>,
    config: &Settings,
    dir: &Path,
    store: &ObjectStore,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<Metrics, Error> {
    let mut result = Metrics {
        reference: HashMap::new(),
        placements: vec![None; scene.placements.len()],
        world_density: vec![None; scene.placements.len()],
    };
    if !config.adaptive_surface_density
        && !config.metric_charts
        && !config.volumes.iter().any(|v| v.metric_charts)
    {
        return Ok(result);
    }
    let mut selected = HashSet::new();
    let mut inputs = Vec::new();
    let mut opaque = HashMap::new();
    for (id, p) in scene.placements.iter().enumerate() {
        let prim = &scene.primitives[p.primitive];
        if config.probe_primitives.contains(&p.primitive) {
            continue;
        }
        if let std::collections::hash_map::Entry::Vacant(e) = opaque.entry(prim.material) {
            e.insert(
                store.load(&prim.material)?.material()?.factors.alpha_mode == AlphaMode::Opaque,
            );
        }
        if !opaque[&prim.material] {
            continue;
        }
        let t = transform(p.transform)?;
        let src = mesh(store, cache, prim.mesh)?;
        let (lo, hi) = bounds(
            src.vertices
                .iter()
                .map(|v| t.transform_point(v.position).into()),
        );
        let mut multiplier = 1.0_f32;
        let mut enabled = config.metric_charts || config.adaptive_surface_density;
        for vol in config.volumes.iter().filter(|v| v.touches(lo, hi)) {
            multiplier = multiplier.max(vol.multiplier);
            enabled |= vol.metric_charts;
        }
        if enabled {
            selected.insert(prim.mesh.hash);
        }
        let linear = Mat3::from_mat4(glam::Mat4::from_cols_array_2d(&p.transform));
        // A heightfield uses world XZ even when the source is rotated.
        let diagonal =
            Mat3::from_diagonal(Vec3::new(linear.x_axis.x, linear.y_axis.y, linear.z_axis.z));
        let similarity =
            uniform_scale(linear).filter(|_| !ground.contains(&p.primitive) || linear == diagonal);
        let (basis, residual, scale) = similarity.map_or((linear, Mat3::IDENTITY, 1.), |s| {
            (Mat3::IDENTITY, linear, s)
        });
        let target = f64::from(multiplier) * f64::from(config.texels_per_metre.unwrap_or(16.));
        inputs.push((
            id,
            prim.mesh.hash,
            target,
            PlacementMetric {
                primitive: p.primitive,
                basis,
                residual,
                density: scale * target,
            },
        ));
    }
    inputs.retain(|(_, hash, _, _)| selected.contains(hash));
    let mut minima = HashMap::new();
    for (_, hash, _, p) in &inputs {
        let value = minima
            .entry((*hash, p.basis.to_cols_array().map(f32::to_bits)))
            .or_insert(p.density);
        *value = value.min(p.density);
    }
    let mut variants = HashMap::new();
    let mut transformed = HashMap::new();
    let lods: HashMap<_, _> = scene
        .mesh_lods
        .iter()
        .map(|l| (l.source, (l.reduced, l.min_pixels)))
        .collect();
    for (id, hash, target, p) in inputs {
        result.world_density[id] = Some(target);
        let min = minima[&(hash, p.basis.to_cols_array().map(f32::to_bits))];
        let band = ((p.density / min).log2().floor()).exp2();
        let basis = p.basis * band as f32;
        let local_density = p.density / band;
        let mut reference = scene.primitives[p.primitive].mesh;
        if basis != Mat3::IDENTITY {
            let signature = basis.to_cols_array().map(f32::to_bits);
            let mut convert = |r| -> Result<BlobRef, Error> {
                if let Some(&saved) = transformed.get(&(r, signature)) {
                    return Ok(saved);
                }
                let saved = transformed_mesh(r, basis, dir, store, cache, preview)?;
                transformed.insert((r, signature), saved);
                Ok(saved)
            };
            let variant = if let Some(&v) = variants.get(&(p.primitive, signature)) {
                v
            } else {
                let mut prim = scene.primitives[p.primitive].clone();
                prim.mesh = convert(reference)?;
                if let Some(&(low, min_pixels)) = lods.get(&reference) {
                    let reduced = convert(low)?;
                    if let Some(lod) = scene.mesh_lods.iter_mut().find(|l| l.source == prim.mesh) {
                        if lod.reduced != reduced {
                            return Err("incompatible LOD for metric placement".into());
                        }
                        lod.min_pixels = lod.min_pixels.min(min_pixels);
                    } else if prim.mesh != reduced {
                        scene.mesh_lods.push(MeshLod {
                            source: prim.mesh,
                            reduced,
                            min_pixels,
                        });
                    }
                }
                if let Some(parts) = scene.virtual_shadow_meshes.get(&reference.hash) {
                    let pieces = parts
                        .iter()
                        .copied()
                        .map(&mut convert)
                        .collect::<Result<Vec<_>, _>>()?;
                    scene.virtual_shadow_meshes.insert(prim.mesh.hash, pieces);
                }
                let v = scene.primitives.len();
                scene.primitives.push(prim);
                if let Some(physical) = &mut scene.physical {
                    physical
                        .surfaces
                        .push(physical.surfaces[p.primitive].clone());
                }
                if ground.contains(&p.primitive) {
                    ground.insert(v);
                }
                variants.insert((p.primitive, signature), v);
                v
            };
            reference = scene.primitives[variant].mesh;
            scene.placements[id].primitive = variant;
        }
        if p.basis != Mat3::IDENTITY || band != 1. {
            let place = &mut scene.placements[id];
            let adjusted = p.residual * band.recip() as f32;
            for (dst, src) in place.transform.iter_mut().zip(adjusted.to_cols_array_2d()) {
                dst[..3].copy_from_slice(&src);
            }
        }
        let r = result
            .reference
            .entry(reference.hash)
            .or_insert(local_density);
        *r = r.min(local_density);
        result.placements[id] = Some(local_density);
    }
    Ok(result)
}
