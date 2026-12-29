//! Optional rigid shadow ranges. Only the registration boundary repacks
//! vertices. Visible indices preserve the original triangle and corner order.
use super::{Bounds, GraphError, MeshData, MeshHandle, Meshes, SurfaceVertex, indexed_bounds};
use std::sync::Arc;

// The virtual caster shader uses VertexID / 64 to identify the meshlet
// without a DrawID requirement or a separate per-vertex stream.
const VERTICES: usize = 64;
const TRIANGLES: usize = 124;

/// Triangle grouping at import. The caller can provide existing spatial
/// groups when streamed meshes need a fixed upload size.
#[derive(Clone, Copy, Debug)]
pub enum ShadowPartition<'a> {
    /// Order triangle centroids along a Morton curve, then pack greedily.
    Spatial,
    /// Traverse XZ along a Hilbert curve. Useful for terrain and its
    /// ground cover where height changes should not split a neighbourhood.
    Ground,
    /// One label per triangle. Each distinct label must fit in one meshlet
    /// (64 vertices, 124 triangles). Labels need not be consecutive.
    Labels(&'a [u32]),
}

#[derive(Clone, Copy, Debug)]
pub struct ShadowMeshlet {
    pub bounds: Bounds,
    pub first_index: u32,
    pub index_count: u32,
}

impl ShadowMeshlet {
    /// Maximum number of triangles that always fit in one labelled group,
    /// even when they share no vertices.
    pub const DISCONNECTED_TRIANGLES: usize = if VERTICES / 3 < TRIANGLES {
        VERTICES / 3
    } else {
        TRIANGLES
    };
}

fn morton(bounds: Bounds, p: [f64; 3]) -> u32 {
    let mut key = 0;
    for (axis, x) in p.into_iter().enumerate() {
        let min = f64::from(bounds.min()[axis]);
        let range = f64::from(bounds.max()[axis]) - min;
        if range > 0. {
            let value = ((x - min) / range * 1023.).clamp(0., 1023.) as u32;
            for bit in 0..10 {
                key |= ((value >> bit) & 1) << (3 * bit + axis);
            }
        }
    }
    key
}

// Use the same scale in X and Z. Independently normalizing a long
// narrow patch scatters neighbouring triangles in the shadow stream.
fn ground_key(bounds: Bounds, center: [f64; 3]) -> u32 {
    let min = bounds.min().map(f64::from);
    let max = bounds.max().map(f64::from);
    let side = (max[0] - min[0]).max(max[2] - min[2]);
    if side == 0. {
        return 0;
    }
    let coordinate = |i: usize| ((center[i] - min[i]) / side * 65535.).clamp(0., 65535.) as u32;
    hilbert_xz(coordinate(0), coordinate(2))
}

fn hilbert_xz(mut x: u32, mut z: u32) -> u32 {
    let mut key = 0;
    for bit in (0..16).rev() {
        let a = (x >> bit) & 1;
        let b = (z >> bit) & 1;
        key = (key << 2) | ((3 * a) ^ b);
        // Rotate the lower quadrants to join the end of each subcurve
        // to the start of the next. Only the lower bits remain in use.
        if b == 0 {
            if a != 0 {
                x = !x;
                z = !z;
            }
            std::mem::swap(&mut x, &mut z);
        }
    }
    key
}

impl MeshData {
    /// Create static surface geometry with additional spatially coherent VSM
    /// ranges. This trades an index copy and some vertex duplication for
    /// tighter page culling. Use only on complete, rigid meshes.
    pub fn surface_with_shadow_meshlets(
        vertices: &[SurfaceVertex],
        indices: &[u32],
        partition: ShadowPartition<'_>,
    ) -> Result<Self, GraphError> {
        Self::pack_shadow_meshlets(vertices, None, indices, partition, false)
    }

    /// Spatially partition a rigid caster with a second material chart.
    /// Keep both UV sets attached to their source corner across duplication.
    pub fn surface_uv1_with_shadow_meshlets(
        vertices: &[SurfaceVertex],
        uv1: &[[f32; 2]],
        indices: &[u32],
        partition: ShadowPartition<'_>,
    ) -> Result<Self, GraphError> {
        if vertices.len() != uv1.len() || !uv1.iter().flatten().copied().all(f32::is_finite) {
            return Err(GraphError::invalid_input(
                "material UV1 must provide a finite pair per vertex",
            ));
        }
        Self::pack_shadow_meshlets(vertices, Some(uv1), indices, partition, false)
    }

    /// Normalised unit square with the parent surface in UV0. Keep the
    /// extrema of both surfaces in every independently culled VSM group.
    pub fn terrain_patch(
        vertices: &[SurfaceVertex],
        uv1: &[[f32; 2]],
        indices: &[u32],
    ) -> Result<Self, GraphError> {
        if vertices.len() != uv1.len()
            || !uv1.iter().flatten().copied().all(f32::is_finite)
            || vertices.iter().any(|v| {
                let [x, _, z] = v.position();
                !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&z)
            })
        {
            return Err(GraphError::invalid_input("invalid terrain patch lattice"));
        }
        Self::pack_shadow_meshlets(vertices, Some(uv1), indices, ShadowPartition::Ground, true)
    }

    fn pack_shadow_meshlets(
        vertices: &[SurfaceVertex],
        uv1: Option<&[[f32; 2]]>,
        indices: &[u32],
        partition: ShadowPartition<'_>,
        patch: bool,
    ) -> Result<Self, GraphError> {
        if indices.is_empty()
            || !indices.len().is_multiple_of(3)
            || indices.len() > u32::MAX as usize / 2
            || indices.iter().any(|&i| i as usize >= vertices.len())
        {
            return Err(GraphError::invalid_input(
                "invalid shadow meshlet triangles",
            ));
        }
        let point = |i: usize| vertices[i].position();
        let triangles = indices.as_chunks::<3>().0;
        let mut order: Vec<_> = match partition {
            ShadowPartition::Spatial | ShadowPartition::Ground => {
                let bounds = indexed_bounds(indices, point)?;
                triangles
                    .iter()
                    .enumerate()
                    .map(|(i, tri)| {
                        let positions = tri.map(|j| point(j as usize));
                        let center = std::array::from_fn(|k| {
                            positions.iter().map(|p| f64::from(p[k])).sum::<f64>() / 3.
                        });
                        let key = if matches!(partition, ShadowPartition::Ground) {
                            ground_key(bounds, center)
                        } else {
                            morton(bounds, center)
                        };
                        (key, i)
                    })
                    .collect()
            }
            ShadowPartition::Labels(labels) => {
                if labels.len() != triangles.len() {
                    return Err(GraphError::invalid_input(
                        "one shadow group per triangle required",
                    ));
                }
                labels
                    .iter()
                    .enumerate()
                    .map(|(i, &label)| (label, i))
                    .collect()
            }
        };
        order.sort_unstable();
        let mut remap = vec![u32::MAX; vertices.len()];
        let mut packed = Vec::with_capacity(vertices.len());
        let mut chart = Vec::with_capacity(uv1.map_or(0, <[_]>::len));
        let mut stream = Vec::with_capacity(indices.len() * 2);
        stream.resize(indices.len(), 0);
        let mut meshlets = Vec::new();
        let mut next = 0;
        while next < order.len() {
            let start = stream.len();
            let base = packed.len();
            if base > u32::MAX as usize - VERTICES {
                return Err(GraphError::invalid_input("shadow vertex overflow"));
            }
            let mut used = [0; VERTICES];
            let label = order[next].0;
            while next < order.len() && stream.len() - start < TRIANGLES * 3 {
                if matches!(partition, ShadowPartition::Labels(_)) && order[next].0 != label {
                    break;
                }
                let source = order[next].1;
                let tri = triangles[source];
                let extra = (0..3)
                    .filter(|&j| remap[tri[j] as usize] == u32::MAX && !tri[..j].contains(&tri[j]))
                    .count();
                if packed.len() - base + extra > VERTICES {
                    break;
                }
                for (corner, i) in tri.into_iter().enumerate() {
                    let index = &mut remap[i as usize];
                    if *index == u32::MAX {
                        *index = packed.len() as u32;
                        used[packed.len() - base] = i;
                        packed.push(vertices[i as usize]);
                        if let Some(uv) = uv1 {
                            chart.push(uv[i as usize]);
                        }
                    }
                    stream[3 * source + corner] = *index;
                    stream.push(*index);
                }
                next += 1;
            }
            if matches!(partition, ShadowPartition::Labels(_))
                && order.get(next).is_some_and(|p| p.0 == label)
            {
                return Err(GraphError::invalid_input(
                    "shadow group exceeds meshlet limits",
                ));
            }
            let mut bounds = indexed_bounds(&stream[start..], |i| packed[i].position())?;
            if patch {
                let parent = indexed_bounds(&stream[start..], |i| packed[i].parent_position())?;
                bounds = union(bounds, parent)?;
            }
            meshlets.push(ShadowMeshlet {
                bounds,
                first_index: start as u32,
                index_count: (stream.len() - start) as u32,
            });
            for &i in &used[..packed.len() - base] {
                remap[i as usize] = u32::MAX;
            }
            packed.resize(base + VERTICES, packed[base]);
            if uv1.is_some() {
                chart.resize(base + VERTICES, chart[base]);
            }
        }
        let mut data = if uv1.is_some() {
            Self::encode_surface_uv1(&packed, &chart, &stream)?
        } else {
            Self::surface(&packed, &stream)?
        };
        if patch {
            for group in &meshlets {
                data.bounds = union(data.bounds, group.bounds)?;
            }
        }
        data.shadow_meshlets = Some(meshlets.into());
        Ok(data)
    }
}

fn union(a: Bounds, b: Bounds) -> Result<Bounds, GraphError> {
    Bounds::new(
        std::array::from_fn(|i| a.min()[i].min(b.min()[i])),
        std::array::from_fn(|i| a.max()[i].max(b.max()[i])),
    )
}

impl Meshes {
    pub fn shadow_meshlets(&self, mesh: MeshHandle) -> Option<Arc<[ShadowMeshlet]>> {
        // Match the resident index buffer even during a staged replacement.
        self.assets
            .get(&mesh)?
            .active
            .as_ref()?
            .layout
            .shadow_meshlets
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_shadow_groups_cover_the_parent_extrema() {
        let mut vertices = Vec::new();
        for (p, coarse) in [([0., 0., 0.], -7.), ([0., 1., 1.], 9.), ([1., -1., 0.], 2.)] {
            vertices.push(
                SurfaceVertex::new(
                    p,
                    [0., 1., 0.],
                    [1., 0., 0., 1.],
                    SurfaceVertex::patch_uv(coarse, [63; 2], 64, [0.; 2]).unwrap(),
                )
                .unwrap(),
            );
        }
        let mesh = MeshData::terrain_patch(&vertices, &[[0.; 2]; 3], &[0, 1, 2]).unwrap();
        assert_eq!(mesh.bounds.min(), [0., -7., 0.]);
        assert_eq!(mesh.bounds.max(), [1., 9., 1.]);
        let g = mesh.shadow_meshlets.unwrap()[0].bounds;
        assert_eq!(g.min(), mesh.bounds.min());
        assert_eq!(g.max(), mesh.bounds.max());
        assert_eq!(
            SurfaceVertex::patch_uv(4., [63; 2], 64, [2., 1.]).unwrap(),
            [4., f32::from_bits(0x407f_ffff)]
        );
        assert!(SurfaceVertex::patch_uv(0., [0, 4], 4, [0.; 2]).is_err());
        assert!(SurfaceVertex::patch_uv(0., [0, 0], 4, [0., f32::NAN]).is_err());
        for i in 0..64 {
            let packed = SurfaceVertex::patch_uv(
                -1.,
                [i, 63 - i],
                64,
                [f32::from(i) / 31.5, 1. - f32::from(i) / 63.],
            )
            .unwrap()[1];
            assert!(packed.is_normal());
            let key = packed.to_bits() - 0x0080_0000;
            assert_eq!(
                [0, 6, 12, 18, 24].map(|shift| ((key >> shift) & 63u32) as u16),
                [i, 63 - i, 63, i, 63 - i]
            );
        }
    }

    #[test]
    fn shadow_meshlets_keep_secondary_uvs_at_shared_vertices() {
        let vertices: Vec<_> = (0..68)
            .map(|i| {
                SurfaceVertex::new([i as f32, 0., 1.], [0., 1., 0.], [1., 0., 0., 1.], [0., 0.])
                    .unwrap()
            })
            .collect();
        let mut uv: Vec<_> = (0..68).map(|i| [i as f32 * 1.25, -(i as f32)]).collect();
        let indices: Vec<_> = (1..66u32).flat_map(|i| [0, i, i + 1]).collect();
        let make = |chart: &[[f32; 2]]| {
            MeshData::surface_uv1_with_shadow_meshlets(
                &vertices,
                chart,
                &indices,
                ShadowPartition::Spatial,
            )
        };
        let data = make(&uv).unwrap();
        let packed = data.geometry.vertex_bytes();
        let stride = SurfaceVertex::UV1_STRIDE as usize;
        let stream = data.geometry.index_bytes().as_chunks::<4>().0;
        assert!(data.shadow_meshlets.as_ref().unwrap().len() > 1);
        for (i, &word) in stream.iter().enumerate() {
            let j = u32::from_le_bytes(word);
            let record = &packed[j as usize * stride..][..stride];
            let source = f32::from_le_bytes(record[..4].try_into().unwrap()) as usize;
            if i < indices.len() {
                assert_eq!(source, indices[i] as usize);
            }
            assert_eq!(
                &record[stride - 8..],
                uv[source].map(f32::to_le_bytes).as_flattened()
            );
        }
        assert!(make(&uv[..67]).is_err());
        uv[67][0] = f32::NAN;
        assert!(make(&uv).is_err());
    }

    #[test]
    fn horizontal_order_visits_adjacent_cells() {
        let mut cells = Vec::new();
        for x in 0..16 {
            for z in 0..16 {
                cells.push((hilbert_xz(x << 12, z << 12), x, z));
            }
        }
        cells.sort_unstable();
        for pair in cells.windows(2) {
            let [(a, x, z), (b, u, v)] = [pair[0], pair[1]];
            assert_ne!(a, b);
            assert_eq!(x.abs_diff(u) + z.abs_diff(v), 1);
        }
    }

    #[test]
    fn partition_preserves_faces_winding_and_encloses_every_vertex() {
        for partition in [ShadowPartition::Spatial, ShadowPartition::Ground] {
            check_partition(partition);
        }
    }

    fn check_partition(partition: ShadowPartition<'_>) {
        let vertices: Vec<_> = (0..300)
            .map(|i| {
                SurfaceVertex::new(
                    [(i * 89 % 301) as f32, (i % 7) as f32, 2.],
                    [0., 1., 0.],
                    [1., 0., 0., 1.],
                    [i as f32, 0.],
                )
                .unwrap()
            })
            .collect();
        let indices: Vec<_> = (0..300).collect();
        let mesh = MeshData::surface_with_shadow_meshlets(&vertices, &indices, partition).unwrap();
        let ranges = mesh.shadow_meshlets.as_ref().unwrap();
        let packed = mesh.geometry.vertex_bytes();
        let stride = mesh.geometry.vertex_stride() as usize;
        let stream: Vec<_> = mesh
            .geometry
            .index_bytes()
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect();
        let (camera, shadow) = stream.split_at(indices.len());
        for (&i, v) in camera.iter().zip(&vertices) {
            let start = i as usize * stride;
            assert_eq!(packed[start..start + stride], v.encode());
        }
        let faces = |values: &[u32]| {
            let mut tris = values.as_chunks::<3>().0.to_vec();
            tris.sort_unstable();
            tris
        };
        assert_eq!(faces(camera), faces(shadow));
        assert!(ranges.len() > 1);
        for (ordinal, m) in ranges.iter().enumerate() {
            assert!(m.index_count <= 3 * 124);
            for &index in &stream[m.first_index as usize..][..m.index_count as usize] {
                assert_eq!(index as usize / VERTICES, ordinal);
                let v = packed[index as usize * stride..][..12].as_chunks::<4>().0;
                for (axis, &word) in v.iter().enumerate() {
                    let x = f32::from_le_bytes(word);
                    assert!((m.bounds.min()[axis]..=m.bounds.max()[axis]).contains(&x));
                }
            }
        }
        assert!(
            MeshData::surface_with_shadow_meshlets(&vertices, &[0, 1, 300], partition).is_err()
        );
        let mut meshes = Meshes::new(super::super::MeshCapacity {
            meshes: 1,
            retired_mesh_versions: 1,
        })
        .unwrap();
        let handle = meshes.create(mesh).unwrap();
        assert_eq!(
            meshes.source_index_count(handle).unwrap(),
            indices.len() as u32
        );
        assert_eq!(
            meshes.geometry(handle).unwrap().index_count(),
            2 * indices.len() as u32
        );
        meshes
            .update(handle, MeshData::surface(&vertices, &indices[..6]).unwrap())
            .unwrap();
        assert_eq!(meshes.source_index_count(handle).unwrap(), 6);
    }

    #[test]
    fn supplied_labels_preserve_fixed_vertex_slots_or_fail_at_import() {
        let vertices: Vec<_> = (0..66)
            .map(|i| {
                SurfaceVertex::new(
                    [i as f32, (i % 2) as f32, 0.],
                    [0., 0., 1.],
                    [1., 0., 0., 1.],
                    [0., 0.],
                )
                .unwrap()
            })
            .collect();
        let indices = (0..66).collect::<Vec<_>>();
        let pack = |labels: &[u32]| {
            MeshData::surface_with_shadow_meshlets(
                &vertices,
                &indices,
                ShadowPartition::Labels(labels),
            )
        };
        assert!(pack(&[0; 21]).is_err());
        assert!(pack(&[0; 22]).is_err());
        let mesh = pack(&std::array::from_fn::<_, 22, _>(|i| 3 + (i % 2) as u32)).unwrap();
        assert_eq!(mesh.geometry.vertex_count(), 128);
        assert_eq!(mesh.shadow_meshlets.unwrap().len(), 2);
    }
}
