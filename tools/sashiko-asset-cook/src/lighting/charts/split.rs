use super::*;
use sashiko_asset::{
    MeshVertex,
    scene::{MeshLod, Placement},
};

#[derive(Clone, Copy)]
pub(in crate::lighting) struct Plane {
    pub(in crate::lighting) axis: usize,
    pub(in crate::lighting) edge: f32,
}

impl Plane {
    fn through(mesh: &MeshBlob) -> Result<Self, Error> {
        let (lo, hi) = bounds(
            mesh.indices
                .iter()
                .map(|&i| mesh.vertices[i as usize].position.into()),
        );
        let span = hi.as_dvec3() - lo.as_dvec3();
        let axis = (0..3).max_by(|&a, &b| span[a].total_cmp(&span[b])).unwrap();
        let edge = f32::midpoint(lo[axis], hi[axis]);
        if edge <= lo[axis] || edge >= hi[axis] {
            return Err("metric receiver cannot be subdivided at representable coordinates".into());
        }
        Ok(Self { axis, edge })
    }

    fn cut(self, mesh: &MeshBlob) -> Result<[MeshBlob; 2], Error> {
        let mut halves = std::array::from_fn(|_| MeshBlob {
            vertices: vec![],
            indices: vec![],
        });
        let mut remaps: [HashMap<[u32; 12], u32>; 2] = Default::default();
        for indices in mesh.indices.as_chunks::<3>().0 {
            let face = indices.map(|i| mesh.vertices[i as usize]);
            let sides = face.map(|v| v.position[self.axis]);
            // Faces exactly on the cut belong to the lower half only.
            let lower = sides.iter().all(|&p| p <= self.edge);
            let upper = sides.iter().all(|&p| p >= self.edge);
            for side in 0..2 {
                if lower && side == 1 || !lower && upper && side == 0 {
                    continue;
                }
                let clipped;
                let polygon = if lower || upper {
                    &face[..]
                } else {
                    clipped = tiles::clip(&face, self.axis, self.edge, side == 1);
                    &clipped
                };
                for i in 2..polygon.len() {
                    let tri = [polygon[0], polygon[i - 1], polygon[i]];
                    let [a, b, c] = tri.map(|v| Vec3::from(v.position).as_dvec3());
                    if !lower && !upper && (b - a).cross(c - a) == glam::DVec3::ZERO {
                        continue;
                    }
                    let dest = &mut halves[side];
                    for v in tri {
                        let key = vertex_key(v);
                        let index = match remaps[side].entry(key) {
                            std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                            std::collections::hash_map::Entry::Vacant(entry) => {
                                let id = u32::try_from(dest.vertices.len())?;
                                dest.vertices.push(v);
                                *entry.insert(id)
                            }
                        };
                        dest.indices.push(index);
                    }
                }
            }
        }
        Ok(halves)
    }
}

pub(in crate::lighting) fn vertex_key(v: MeshVertex) -> [u32; 12] {
    let [x, y, z] = v.position;
    let [nx, ny, nz] = v.normal;
    let [tx, ty, tz, tw] = v.tangent;
    let [u, w] = v.uv;
    [x, y, z, nx, ny, nz, tx, ty, tz, tw, u, w].map(f32::to_bits)
}

pub(in crate::lighting) struct Parts {
    pub mesh: BlobRef,
    pub lod: Option<(BlobRef, f32)>,
    pub shadows: Vec<BlobRef>,
}

pub(super) fn partition(
    source: &MeshBlob,
    reduced: Option<(&MeshBlob, f32)>,
    shadow_parts: &[BlobRef],
    dir: &Path,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<[Parts; 2], Error> {
    let plane = Plane::through(source)?;
    partition_at(plane, source, reduced, shadow_parts, dir, cache, preview)
}

pub(in crate::lighting) fn partition_at(
    plane: Plane,
    source: &MeshBlob,
    reduced: Option<(&MeshBlob, f32)>,
    shadow_parts: &[BlobRef],
    dir: &Path,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<[Parts; 2], Error> {
    let high = plane.cut(source)?;
    if high.iter().any(|m| m.indices.is_empty()) {
        return Err("metric receiver split produced an empty source half".into());
    }
    let mut low = if let Some((m, _)) = reduced {
        Some(plane.cut(m)?.into_iter())
    } else {
        None
    };
    let mut shadow_pieces: [Vec<BlobRef>; 2] = Default::default();
    let store = ObjectStore::new(dir);
    for &reference in shadow_parts {
        let shadow = mesh(&store, cache, reference)?;
        for (side, m) in plane.cut(&shadow)?.into_iter().enumerate() {
            if !m.indices.is_empty() {
                shadow_pieces[side].push(tiles::save_mesh(m, dir, cache, preview)?);
            }
        }
    }
    let mut parts = Vec::with_capacity(2);
    for (side, m) in high.into_iter().enumerate() {
        // Preserve an empty half of a reduced LOD as a zero-area primitive.
        // Otherwise the runtime would draw that half at full detail in the far LOD.
        let lod = if let Some(iter) = low.as_mut() {
            let mut small = iter.next().unwrap();
            if small.indices.is_empty() {
                small.vertices.push(m.vertices[m.indices[0] as usize]);
                small.indices = vec![0; 3];
            }
            Some((
                tiles::save_mesh(small, dir, cache, preview)?,
                reduced.unwrap().1,
            ))
        } else {
            None
        };
        let r = tiles::save_mesh(m, dir, cache, preview)?;
        parts.push(Parts {
            mesh: r,
            lod: lod.filter(|(small, _)| *small != r),
            shadows: std::mem::take(&mut shadow_pieces[side]),
        });
    }
    let [a, b] = parts.try_into().ok().unwrap();
    Ok([a, b])
}

pub(in crate::lighting) fn register_part(
    scene: &mut ScenePackage,
    primitive: usize,
    part: Parts,
) -> Result<usize, Error> {
    let mut child = scene.primitives[primitive].clone();
    child.mesh = part.mesh;
    let child_id = scene.primitives.len();
    scene.primitives.push(child);
    if let Some(physical) = &mut scene.physical {
        physical.surfaces.push(physical.surfaces[primitive].clone());
    }
    if let Some((reduced, min_pixels)) = part.lod {
        if let Some(lod) = scene.mesh_lods.iter_mut().find(|l| l.source == part.mesh) {
            if lod.reduced != reduced {
                return Err("split metric mesh has incompatible reduced LODs".into());
            }
            lod.min_pixels = lod.min_pixels.min(min_pixels);
        } else {
            scene.mesh_lods.push(MeshLod {
                source: part.mesh,
                reduced,
                min_pixels,
            });
        }
    }
    if !part.shadows.is_empty() {
        scene
            .virtual_shadow_meshes
            .insert(part.mesh.hash, part.shadows);
    }
    Ok(child_id)
}

pub(in crate::lighting) fn append(
    scene: &mut ScenePackage,
    primitive: usize,
    parts: [Parts; 2],
    chart_sources: &mut Vec<usize>,
    placed: &mut HashMap<usize, Vec<usize>>,
) -> Result<[usize; 2], Error> {
    let mut children = [0; 2];
    for (side, part) in parts.into_iter().enumerate() {
        children[side] = register_part(scene, primitive, part)?;
    }
    for id in placed.remove(&primitive).unwrap() {
        let placement = &mut scene.placements[id];
        placement.primitive = children[0];
        let transform = placement.transform;
        let lod_world_bounds = placement.lod_world_bounds;
        placed.entry(children[0]).or_default().push(id);
        placed
            .entry(children[1])
            .or_default()
            .push(scene.placements.len());
        scene.placements.push(Placement {
            lod_world_bounds,
            primitive: children[1],
            lightmap: None,
            transform,
        });
        chart_sources.push(chart_sources[id]);
    }
    Ok(children)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_vertical_surface_at_identical_positions_on_both_sides() {
        let source = MeshBlob {
            vertices: [[0., 0.], [0., 200.], [10., 200.], [10., 0.]]
                .map(|uv| MeshVertex {
                    position: [2., uv[1], uv[0]],
                    uv,
                    normal: [1., 0., 0.],
                    tangent: [0., 0., 1., 1.],
                })
                .into(),
            indices: vec![0, 1, 2, 0, 2, 3],
        };
        let cut = Plane::through(&source).unwrap();
        let halves = cut.cut(&source).unwrap();
        let seam = |m: &MeshBlob| {
            let mut points: Vec<_> = m
                .vertices
                .iter()
                .copied()
                .filter(|v| v.position[1] == cut.edge)
                .map(vertex_key)
                .collect();
            points.sort_unstable();
            points
        };
        assert_eq!(seam(&halves[0]), seam(&halves[1]));
        assert_eq!(seam(&halves[0]).len(), 3);
        for m in halves {
            let area = m
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|idx| {
                    let [a, b, c] = idx.map(|i| Vec3::from(m.vertices[i as usize].position));
                    (b - a).cross(c - a).x / 2.
                })
                .sum::<f32>();
            assert_eq!(area, 1000.);
            for v in m.vertices {
                assert_eq!(v.uv, [v.position[2], v.position[1]]);
            }
        }
    }
}
