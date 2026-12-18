//! Immutable geometry for inline traversal on the runtime's own Vulkan device.
use super::{Resident, storage};
use crate::{
    acceleration::{GeometryClass, Instance, PoolConfig, TriangleLayout},
    capacity::ResourceClass,
    graph::{BufferDesc, GraphCapacity, GraphPool},
    program::StaticRayQueryScene,
    vulkan::{FrameCapacity, VulkanRuntime},
};
use std::{num::NonZeroU32, sync::Arc, time::Duration};

// Drop the scene before the mesh. Each allocation owns its buffer and device.
struct Geometry {
    tlas: Arc<Resident>,
    blas: Arc<Resident>,
}

impl VulkanRuntime {
    /// Prepare an immutable TLAS at a setup boundary. The primitive ID is the
    /// source triangle index. Return the binding and retained AS allocation bytes.
    pub fn build_opaque_ray_query_scene(
        &self,
        triangles: &[[[f32; 3]; 3]],
    ) -> Result<(StaticRayQueryScene, u64), Box<dyn std::error::Error>> {
        if !self.ray_query_enabled() {
            return Err("runtime requires enabled Vulkan ray queries".into());
        }
        if triangles.is_empty()
            || triangles.len() > u32::MAX as usize / 3
            || triangles.iter().flatten().flatten().any(|x| !x.is_finite())
        {
            return Err("invalid opaque triangle vertices".into());
        }
        let count = NonZeroU32::new(triangles.len() as u32).ok_or("empty scene")?;
        let layout = TriangleLayout {
            vertices: 3 * count.get(),
            triangles: count.get(),
            stride: 12,
            deformable: false,
        };
        let mut pool = self
            .prepare_acceleration(PoolConfig {
                geometries: &[GeometryClass { layout, slots: 1 }],
                compact: &[],
                instances: 1,
                scenes: 1,
                hit_records: count,
                max_bytes: u64::MAX,
            })?
            .ok_or("opaque scene exceeds device AS limits")?;
        let vertices = u64::from(layout.vertices);
        let sizes = [12 * vertices, 4 * vertices, 64];
        let upload = usize::try_from(sizes.iter().sum::<u64>())?;
        let capacity = GraphCapacity {
            upload_bytes: upload,
            ..GraphCapacity::default()
        };
        let mut graphs = GraphPool::new(capacity, 1)?;
        let mut graph = graphs.begin()?;
        let points = graph.buffer("opaque positions", BufferDesc { size: sizes[0] })?;
        let indices = graph.buffer("opaque indices", BufferDesc { size: sizes[1] })?;
        {
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(sizes[0] as usize)?;
            bytes.extend(
                triangles
                    .iter()
                    .flatten()
                    .flatten()
                    .flat_map(|f| f.to_le_bytes()),
            );
            graph.upload_buffer("positions", points, 0, &bytes)?;
            bytes.clear();
            bytes.extend((0..layout.vertices).flat_map(u32::to_le_bytes));
            graph.upload_buffer("indices", indices, 0, &bytes)?;
        }
        // SAFETY: Both private buffers are populated in full by this graph.
        // Vertices are finite, indices are 0..vertices and there is no refit.
        let (blas, _) = unsafe { pool.triangles(&mut graph, layout, points, indices, None)? };
        let view = pool.scene(
            &mut graph,
            [Instance {
                blas: &blas,
                transform: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
                record_offset: 0,
                mask: 255,
            }],
            None,
        )?;
        let graph = graph.compile()?;
        // Include offset padding for three separate staging ranges.
        let alignment = self.owner.device.limits().non_coherent_atom_size.max(16);
        let staging = sizes
            .map(|n| n.next_multiple_of(alignment))
            .into_iter()
            .sum();
        let mut build = self.acceleration_build_context(staging)?;
        build.prepare_working_set(
            FrameCapacity {
                graph: capacity,
                work_slots: 1,
                result_slots: 1,
                metadata_slots: 1,
                ..Default::default()
            },
            &sizes.map(|size| ResourceClass::Buffer {
                desc: BufferDesc { size },
                count: 1,
            }),
        )?;
        let mut submitted = build.submit(&graph)?;
        submitted
            .wait(Duration::from_secs(30))?
            .ok_or("opaque scene build timed out")?;
        if !view.submitted() || !blas.submitted() {
            return Err("opaque scene was not built".into());
        }
        let geometry = Arc::new(Geometry {
            tlas: storage(&view.slot.native).resident.clone(),
            blas: storage(&blas.slot.native).resident.clone(),
        });
        let allocated =
            geometry.tlas.buffer.allocation_bytes() + geometry.blas.buffer.allocation_bytes();
        // SAFETY: Graph completion on this device precedes publication. Neither
        // slot is reused, and the binding retains both immutable allocations.
        let binding = unsafe {
            StaticRayQueryScene::new(
                self.external_device(),
                geometry.tlas.handle,
                count,
                geometry,
            )
        };
        Ok((binding, allocated))
    }
}
