//! Optional rigid shadow ranges. Only the registration boundary repacks
//! vertices. Visible indices preserve the original triangle and corner order.
use super::{Bounds, GraphError, MeshData, MeshHandle, Meshes, PbrVertex, indexed_bounds};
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
    /// One label per triangle. Each distinct label must fit in one meshlet
    /// (64 vertices, 124 triangles). Labels need not be consecutive.
    Labels(&'a [u32]),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ShadowMeshlet {
    pub bounds: Bounds,
    pub first_index: u32,
    pub index_count: u32,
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

impl MeshData {
    /// Create static PBR geometry with additional spatially coherent VSM
    /// ranges. This trades an index copy and some vertex duplication for
    /// tighter page culling. Use only on complete, rigid meshes.
    pub fn pbr_with_shadow_meshlets(
        vertices: &[PbrVertex],
        indices: &[u32],
        partition: ShadowPartition<'_>,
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
            ShadowPartition::Spatial => {
                let bounds = indexed_bounds(indices, point)?;
                triangles
                    .iter()
                    .enumerate()
                    .map(|(i, tri)| {
                        let positions = tri.map(|j| point(j as usize));
                        let center = std::array::from_fn(|k| {
                            positions.iter().map(|p| f64::from(p[k])).sum::<f64>() / 3.
                        });
                        (morton(bounds, center), i)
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
            meshlets.push(ShadowMeshlet {
                bounds: indexed_bounds(&stream[start..], |i| packed[i].position())?,
                first_index: start as u32,
                index_count: (stream.len() - start) as u32,
            });
            for &i in &used[..packed.len() - base] {
                remap[i as usize] = u32::MAX;
            }
            packed.resize(base + VERTICES, packed[base]);
        }
        let mut data = Self::pbr(&packed, &stream)?;
        data.shadow_meshlets = Some(meshlets.into());
        Ok(data)
    }
}

impl Meshes {
    pub(crate) fn shadow_meshlets(&self, mesh: MeshHandle) -> Option<Arc<[ShadowMeshlet]>> {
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
    fn partition_preserves_faces_winding_and_encloses_every_vertex() {
        let vertices: Vec<_> = (0..300)
            .map(|i| {
                PbrVertex::new(
                    [(i * 89 % 301) as f32, (i % 7) as f32, 2.],
                    [0., 1., 0.],
                    [1., 0., 0., 1.],
                    [i as f32, 0.],
                )
                .unwrap()
            })
            .collect();
        let indices: Vec<_> = (0..300).collect();
        let mesh =
            MeshData::pbr_with_shadow_meshlets(&vertices, &indices, ShadowPartition::Spatial)
                .unwrap();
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
            MeshData::pbr_with_shadow_meshlets(&vertices, &[0, 1, 300], ShadowPartition::Spatial)
                .is_err()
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
            .update(handle, MeshData::pbr(&vertices, &indices[..6]).unwrap())
            .unwrap();
        assert_eq!(meshes.source_index_count(handle).unwrap(), 6);
    }

    #[test]
    fn supplied_labels_preserve_fixed_vertex_slots_or_fail_at_import() {
        let vertices: Vec<_> = (0..66)
            .map(|i| {
                PbrVertex::new(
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
            MeshData::pbr_with_shadow_meshlets(&vertices, &indices, ShadowPartition::Labels(labels))
        };
        assert!(pack(&[0; 21]).is_err());
        assert!(pack(&[0; 22]).is_err());
        let mesh = pack(&std::array::from_fn::<_, 22, _>(|i| 3 + (i % 2) as u32)).unwrap();
        assert_eq!(mesh.geometry.vertex_count(), 128);
        assert_eq!(mesh.shadow_meshlets.unwrap().len(), 2);
    }
}
