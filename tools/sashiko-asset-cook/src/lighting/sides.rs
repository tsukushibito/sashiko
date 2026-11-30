use super::*;
use glam::DVec3;
use sashiko_asset::scene::Placement;
use std::ops::Range;

// Work on the unsplit, opaque geometry. Welding only exactly identical world
// positions closes ordinary material/vertex seams without sealing real cracks.
#[derive(Default)]
struct Topology {
    vertices: Vec<DVec3>,
    indices: HashMap<[u32; 3], u32>,
    faces: Vec<[u32; 3]>,
}

impl Topology {
    fn insert(&mut self, mesh: &MeshBlob, t: Transform) -> Result<Range<usize>, Error> {
        let first = self.faces.len();
        let mut vertices = Vec::with_capacity(mesh.vertices.len());
        for vertex in &mesh.vertices {
            let p = t.transform_point(vertex.position);
            let key = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
            let next = u32::try_from(self.vertices.len())?;
            let index = *self.indices.entry(key).or_insert_with(|| {
                self.vertices.push(Vec3::from(p).as_dvec3());
                next
            });
            vertices.push(index);
        }
        for face in mesh.indices.as_chunks::<3>().0 {
            let mut triangle = face.map(|i| vertices[i as usize]);
            if t.mirrored() {
                triangle.swap(1, 2);
            }
            self.faces.push(triangle);
        }
        Ok(first..self.faces.len())
    }

    fn enclosed(self, eyes: &[DVec3]) -> Vec<bool> {
        let Self {
            vertices,
            faces,
            indices,
        } = self;
        drop(indices);
        let adjacent = topology::neighbours(&faces, |i| i);
        let mut visited = vec![false; faces.len()];
        let mut enclosed = vec![false; faces.len()];
        let mut members = Vec::new();
        for seed in 0..faces.len() {
            if visited[seed] {
                continue;
            }
            members.clear();
            members.push(seed);
            visited[seed] = true;
            let mut closed = true;
            let mut cursor = 0;
            let mut sum = DVec3::ZERO;
            let mut lo = DVec3::splat(f64::INFINITY);
            let mut hi = DVec3::splat(f64::NEG_INFINITY);
            while cursor < members.len() {
                let id = members[cursor];
                cursor += 1;
                for corner in faces[id] {
                    let p = vertices[corner as usize];
                    lo = lo.min(p);
                    hi = hi.max(p);
                    sum += p;
                }
                for &edge in &adjacent[id] {
                    match edge {
                        Some(neighbour) if !visited[neighbour] => {
                            visited[neighbour] = true;
                            members.push(neighbour);
                        }
                        None => closed = false,
                        _ => (),
                    }
                }
            }
            if !closed || eyes.iter().any(|e| e.cmpge(lo).all() && e.cmple(hi).all()) {
                continue;
            }
            // Positive total signed volume alone also accepts inverted lobes of
            // intersecting shells. Require a common point strictly behind every
            // outward face: the oriented solid then decomposes into exclusively
            // positive tetrahedra. Ambiguous concavities keep their back maps.
            let interior = sum / (3. * members.len() as f64);
            if members.iter().all(|&id| {
                let [a, b, c] = faces[id].map(|i| vertices[i as usize] - interior);
                let terms = a * b.cross(c);
                let permanent = a.abs().dot(DVec3::new(
                    (b.y * c.z).abs() + (b.z * c.y).abs(),
                    (b.z * c.x).abs() + (b.x * c.z).abs(),
                    (b.x * c.y).abs() + (b.y * c.x).abs(),
                ));
                terms.element_sum() > 16. * f64::EPSILON * permanent
            }) {
                for &id in &members {
                    enclosed[id] = true;
                }
            }
        }
        enclosed
    }
}

#[derive(Clone, Copy)]
pub(super) struct Source {
    pub placement: usize,
    pub back: bool,
}

// Split only along existing component boundaries. Keep the material vertex
// data bit-for-bit, including authored normals, tangents and texture seams.
fn pieces(mesh: &MeshBlob, enclosed: &[bool]) -> [MeshBlob; 2] {
    let mut result = std::array::from_fn(|_| MeshBlob {
        vertices: Vec::new(),
        indices: Vec::new(),
    });
    let mut remapped = vec![[None; 2]; mesh.vertices.len()];
    for (face, &solid) in mesh.indices.as_chunks::<3>().0.iter().zip(enclosed) {
        let side = usize::from(solid);
        let dst = &mut result[side];
        for &v in face {
            let index = remapped[v as usize][side].get_or_insert_with(|| {
                // At most one output vertex per input u32 index on each side.
                let index = dst.vertices.len() as u32;
                dst.vertices.push(mesh.vertices[v as usize]);
                index
            });
            dst.indices.push(*index);
        }
    }
    result
}

pub(super) fn prepare(
    scene: &mut ScenePackage,
    settings: &Settings,
    dir: &Path,
    store: &ObjectStore,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<Vec<Source>, Error> {
    let mut factors = HashMap::new();
    for p in &scene.primitives {
        if let std::collections::hash_map::Entry::Vacant(e) = factors.entry(p.material) {
            e.insert(store.load(&p.material)?.material()?.factors);
        }
    }
    let mut sources: Vec<_> = scene
        .placements
        .iter()
        .enumerate()
        .map(|(id, p)| {
            let f = factors[&scene.primitives[p.primitive].material];
            Source {
                placement: id,
                back: f.double_sided
                    && f.alpha_mode == AlphaMode::Opaque
                    && !settings.probe_primitives.contains(&p.primitive),
            }
        })
        .collect();
    if !sources.iter().any(|s| s.back) {
        return Ok(sources);
    }
    let variable: HashSet<_> = scene.mesh_lods.iter().map(|lod| lod.source.hash).collect();
    let mut topology = Topology::default();
    let mut ranges = Vec::new();
    for (id, p) in scene.placements.iter().enumerate() {
        let primitive = &scene.primitives[p.primitive];
        // A neighbour can select a different LOD independently at draw time.
        // No face depends on a switchable LOD to complete its enclosure.
        if factors[&primitive.material].alpha_mode == AlphaMode::Opaque
            && !variable.contains(&primitive.mesh.hash)
        {
            let m = mesh(store, cache, primitive.mesh)?;
            let range = topology.insert(&m, transform(p.transform)?)?;
            if sources[id].back {
                ranges.push((id, range));
            }
        }
    }
    let eyes: Vec<_> = scene
        .settings
        .views
        .values()
        .map(|v| Vec3::from(v.position).as_dvec3())
        .collect();
    let closed = topology.enclosed(&eyes);
    for (id, range) in ranges {
        let mask = &closed[range];
        if mask.iter().all(|&solid| solid) {
            sources[id].back = false;
            continue;
        }
        let original = scene.placements[id].primitive;
        let primitive = scene.primitives[original].clone();
        if !mask.iter().any(|&solid| solid)
            || settings.terrain_primitives.contains(&original)
            || scene
                .virtual_shadow_meshes
                .contains_key(&primitive.mesh.hash)
        {
            continue;
        }
        let m = mesh(store, cache, primitive.mesh)?;
        let matrix = scene.placements[id].transform;
        for (side, part) in pieces(&m, mask).into_iter().enumerate() {
            let mut p = primitive.clone();
            p.mesh = tiles::save_mesh(part, dir, cache, preview)?;
            let placement = Placement {
                primitive: scene.primitives.len(),
                transform: matrix,
                lightmap: None,
                lod_world_bounds: scene.placements[id].lod_world_bounds,
            };
            scene.primitives.push(p);
            if let Some(physical) = &mut scene.physical {
                physical.surfaces.push(physical.surfaces[original].clone());
            }
            if side == 0 {
                scene.placements[id] = placement;
            } else {
                scene.placements.push(placement);
                sources.push(Source {
                    placement: id,
                    back: false,
                });
            }
        }
    }
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_asset::MeshVertex;

    fn tetrahedron() -> MeshBlob {
        MeshBlob {
            vertices: [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
                .map(|position| MeshVertex {
                    position,
                    ..Default::default()
                })
                .to_vec(),
            indices: vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
        }
    }

    #[test]
    fn watertight_shell_can_cross_material_seams_under_mirroring() {
        let mut mesh = tetrahedron();
        let mut second = mesh.clone();
        second.indices = mesh.indices.split_off(6);
        // Different UVs and signed zeros on the other material side.
        for v in &mut second.vertices {
            v.uv[0] = 1.;
            if v.position[1] == 0. {
                v.position[1] = -0.;
            }
        }
        let t =
            transform(glam::Mat4::from_scale(Vec3::new(-2., 1., 1.)).to_cols_array_2d()).unwrap();
        let mut scene = Topology::default();
        scene.insert(&mesh, t).unwrap();
        scene.insert(&second, t).unwrap();
        assert_eq!(scene.enclosed(&[]), [true; 4]);
    }

    #[test]
    fn holes_inverted_winding_extra_incidence_and_occupied_interiors_keep_backs() {
        let mesh = tetrahedron();
        let check = |m: &MeshBlob, eyes: &[DVec3]| {
            let mut scene = Topology::default();
            scene.insert(m, Transform::IDENTITY).unwrap();
            scene.enclosed(eyes)
        };
        assert_eq!(check(&mesh, &[DVec3::splat(0.1)]), [false; 4]);
        let mut m = mesh.clone();
        m.indices.truncate(9);
        assert_eq!(check(&m, &[]), [false; 3]);
        let mut m = mesh.clone();
        for face in m.indices.as_chunks_mut::<3>().0 {
            face.swap(0, 1);
        }
        assert_eq!(check(&m, &[]), [false; 4]);
        let mut m = mesh.clone();
        m.indices.extend_from_within(0..3);
        assert_eq!(check(&m, &[]), [false; 5]);
        let mut m = mesh;
        m.indices.swap(0, 1);
        assert_eq!(check(&m, &[]), [false; 4]);
    }

    #[test]
    fn disconnected_sheet_and_solid_keep_each_material_triangle_once() {
        let mut mesh = tetrahedron();
        mesh.vertices
            .extend(
                [[2., 0., 0.], [3., 0., 0.], [2., 1., 0.]].map(|position| MeshVertex {
                    position,
                    uv: [position[0], position[1]],
                    ..Default::default()
                }),
            );
        mesh.indices.extend([4, 5, 6]);
        let mut scene = Topology::default();
        scene.insert(&mesh, Transform::IDENTITY).unwrap();
        let mask = scene.enclosed(&[]);
        assert_eq!(mask, [true, true, true, true, false]);
        let [open, solid] = pieces(&mesh, &mask);
        let corners = |m: &MeshBlob| {
            m.indices
                .iter()
                .map(|&i| m.vertices[i as usize])
                .collect::<Vec<_>>()
        };
        assert_eq!([corners(&solid), corners(&open)].concat(), corners(&mesh));
    }
}
