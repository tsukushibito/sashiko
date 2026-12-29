use super::{AssignedPages, CAMERA_BYTES, LEVELS, PHYSICAL_PAGES, PageRequests, SLOT_BYTES, cull};
use super::{MeshletOptions, VirtualShadowPrograms, programs::CasterPrograms};
use crate::core::{
    graph::{
        Binding, BindingResource, BufferHandle, Graph, GraphCapacityKind, GraphError, ImageHandle,
        IndexedIndirectArgs, IndexedIndirectTemplate, IndexedInstanceBatch, RasterBindings,
        RasterConstants,
    },
    program::{
        BindingLayout, BindingType, RasterParameterLayout, RasterProgramDescriptor, ShaderStages,
    },
};
use crate::{
    material::{AlphaMode, GraphMaterial},
    mesh::{Mesh, ShadowMeshlet},
    passes::pbr::{CoveragePrograms, SHADOW},
    pbr::Transform,
};

// same stream, alpha texture lookup, sidedness and fixed-function
// depth outputs as standard shadows. Integer bounds precede all shader
// loads, including indirections under arbitrary slot/table contents.
pub(super) fn caster_layout<const LIST: usize>() -> &'static RasterProgramDescriptor<'static> {
    const fn vertex(binding: u32, kind: BindingType, size: usize) -> BindingLayout {
        BindingLayout {
            group: 0,
            binding,
            kind,
            min_size: size as u64,
            stages: ShaderStages::VERTEX,
        }
    }

    const {
        &RasterProgramDescriptor {
            parameters: RasterParameterLayout {
                size: 52,
                stages: ShaderStages::VERTEX,
            },
            bindings: &[
                vertex(0, BindingType::Uniform, CAMERA_BYTES),
                SHADOW.bindings[1],
                vertex(2, BindingType::StorageRead, SLOT_BYTES),
                vertex(3, BindingType::StorageRead, LIST),
                SHADOW.bindings[2],
                SHADOW.bindings[3],
            ],
            binding_bytes: &[
                CAMERA_BYTES as u64,
                64,
                SLOT_BYTES as u64,
                LIST as u64,
                0,
                0,
            ],
            shaders: crate::core::program::ShaderBinaries::metadata_only(),
            ..SHADOW
        }
    }
}

/// Prepared host storage for GPU-culling and drawing independent caster meshes.
pub struct CasterBatch {
    whole: Stream,
    grouped: Option<(MeshletOptions, Stream)>,
}

/// One stream shares a culling ABI. The sequence number restores the global
/// light order across ordinary and multi-draw batches in the atlas pass.
struct Stream {
    capacity: usize,
    layout: cull::Layout,
    instances: IndexedInstanceBatch,
    rectangles: Vec<u8>,
    draws: Vec<Draw>,
    ready: Vec<(IndexedIndirectArgs, RasterBindings)>,
}

struct Draw {
    material: GraphMaterial,
    constants: RasterConstants,
    sequence: usize,
}

impl Stream {
    fn new(capacity: usize, layout: cull::Layout) -> Result<Self, GraphError> {
        let instances = IndexedInstanceBatch::grouped(capacity, layout.width)?;
        let padded = capacity.next_multiple_of(layout.alignment());
        padded
            .checked_mul(layout.list)
            .ok_or_else(|| GraphError::invalid_input("virtual caster list size overflow"))?;
        Ok(Self {
            capacity,
            layout,
            instances,
            rectangles: Vec::with_capacity(padded * layout.rect),
            draws: Vec::with_capacity(capacity),
            ready: Vec::with_capacity(capacity),
        })
    }

    fn clear(&mut self) {
        self.instances.clear();
        self.rectangles.clear();
        self.draws.clear();
        self.ready.clear();
    }

    fn push(&mut self, draw: Draw, bounds: [Option<[u32; 4]>; LEVELS]) {
        self.rectangles
            .truncate(self.draws.len() * self.layout.rect);
        for rect in bounds {
            let [x, y, w, h] = rect.unwrap_or([0; 4]);
            self.rectangles
                .extend_from_slice([x, y, x + w, y + h].map(u32::to_le_bytes).as_flattened());
        }
        self.draws.push(draw);
    }

    fn prepare(
        &mut self,
        programs: &CasterPrograms,
        graph: &mut Graph,
        requests: &PageRequests,
        pages: &AssignedPages,
    ) -> Result<(), GraphError> {
        if self.draws.is_empty() {
            return Ok(());
        }
        let padded = self.draws.len().next_multiple_of(self.layout.alignment());
        self.rectangles.resize(padded * self.layout.rect, 0);
        let (lists, counts) =
            programs.record_culling(graph, requests, pages, &self.rectangles, self.capacity)?;
        let encoded = self.instances.encode(graph, cull::ENCODE, counts)?;
        self.ready.clear();
        for (i, args) in encoded.commands().enumerate() {
            let bindings = bind(
                graph,
                programs,
                requests,
                pages,
                self.draws[i].material,
                lists,
                i,
            )?;
            self.ready.push((args, bindings));
        }
        Ok(())
    }
}

impl CasterBatch {
    pub fn new(capacity: usize) -> Result<Self, GraphError> {
        Ok(Self {
            whole: Stream::new(capacity, cull::Layout::WHOLE)?,
            grouped: None,
        })
    }

    pub(super) fn for_scene(
        capacity: usize,
        programs: &VirtualShadowPrograms,
    ) -> Result<Self, GraphError> {
        let mut batch = Self::new(capacity)?;
        if let Some((options, _)) = programs.meshlets.as_deref() {
            batch.grouped = Some((
                *options,
                Stream::new(options.max_groups, cull::Layout::MESHLETS)?,
            ));
        }
        Ok(batch)
    }

    pub fn clear(&mut self) {
        self.whole.clear();
        if let Some((_, stream)) = &mut self.grouped {
            stream.clear();
        }
    }

    pub fn add(
        &mut self,
        requests: &PageRequests,
        mesh: Mesh,
        transform: Transform,
        material: GraphMaterial,
    ) -> Result<(), GraphError> {
        self.add_surface(requests, mesh, transform, material, &[], None)
    }

    pub(super) fn add_surface(
        &mut self,
        requests: &PageRequests,
        mesh: Mesh,
        transform: Transform,
        material: GraphMaterial,
        meshlets: &[ShadowMeshlet],
        projected: Option<[[f64; 2]; 2]>,
    ) -> Result<(), GraphError> {
        if material.alpha_mode() == AlphaMode::Blend {
            return Ok(());
        }
        if mesh.vertex_stride != material.vertex_stride() {
            return Err(GraphError::invalid_input(
                "virtual shadows require the PBR vertex stream",
            ));
        }
        let axes =
            projected.unwrap_or_else(|| project_caster(requests.axes, transform, mesh.bounds));
        let bounds = projected_rectangles(requests, Some(axes));
        if bounds.iter().all(Option::is_none) {
            return Ok(());
        }
        let mut words = [0u32; 13];
        words[..12].copy_from_slice(transform.model_key().as_flattened());
        words[12] = if material.compiled().is_none() {
            transform.virtual_shadow_controls()
        } else {
            transform.shadow_controls()
        };
        let constants = RasterConstants::new(&words)?;
        let mut sequence = self.whole.draws.len();
        if let Some((options, stream)) = &mut self.grouped {
            sequence += stream.draws.len();
            // Either all ranges fit or we submit the complete original mesh.
            if !meshlets.is_empty()
                && meshlets.len().div_ceil(cull::WIDTH) <= stream.capacity - stream.draws.len()
            {
                for group in meshlets.chunks(cull::WIDTH) {
                    stream.meshlets(
                        requests,
                        *options,
                        (mesh, &bounds),
                        transform,
                        group,
                        Draw {
                            material,
                            constants,
                            sequence,
                        },
                    )?;
                    sequence += 1;
                }
                return Ok(());
            }
        }
        let stream = &mut self.whole;
        if stream.draws.len() >= stream.capacity {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::Draws,
                stream.capacity,
                stream.capacity.checked_add(1),
            ));
        }
        stream.instances.push(
            mesh.vertices,
            mesh.indices,
            IndexedIndirectTemplate {
                first_index: mesh.first_index,
                index_count: mesh.index_count,
            },
            PHYSICAL_PAGES as u32,
        )?;
        stream.push(
            Draw {
                material,
                constants,
                sequence,
            },
            bounds,
        );
        Ok(())
    }

    pub fn draw(
        &mut self,
        programs: &super::VirtualShadowPrograms,
        graph: &mut Graph,
        requests: &PageRequests,
        pages: &AssignedPages,
        atlas: ImageHandle,
        preserve: bool,
    ) -> Result<(), GraphError> {
        self.whole
            .prepare(&programs.casters, graph, requests, pages)?;
        let grouped = if let Some((_, stream)) = &mut self.grouped {
            let (_, kernels) = programs
                .meshlets
                .as_deref()
                .ok_or_else(|| GraphError::invalid_input("missing virtual meshlet kernels"))?;
            stream.prepare(kernels, graph, requests, pages)?;
            Some((&*stream, kernels))
        } else {
            None
        };
        programs.draw_atlas(graph, atlas, pages, preserve, |pass| {
            let (mut a, mut b) = (0, 0);
            let total =
                self.whole.draws.len() + grouped.map_or(0, |(stream, _)| stream.draws.len());
            for i in 0..total {
                let (stream, shaders, index) = if let Some((stream, kernels)) = grouped
                    && stream.draws.get(b).is_some_and(|d| d.sequence == i)
                {
                    b += 1;
                    (stream, kernels, b - 1)
                } else {
                    a += 1;
                    (&self.whole, &programs.casters, a - 1)
                };
                let (args, bindings) = stream.ready[index];
                pass.draw_indirect(
                    shaders
                        .coverage
                        .select(&shaders.caster, stream.draws[index].material)?,
                    args,
                    Some(bindings),
                    stream.draws[index].constants,
                )?;
            }
            Ok(())
        })
    }
}

impl Stream {
    fn meshlets(
        &mut self,
        requests: &PageRequests,
        options: MeshletOptions,
        (mesh, whole): (Mesh, &[Option<[u32; 4]>; LEVELS]),
        transform: Transform,
        group: &[ShadowMeshlet],
        draw: Draw,
    ) -> Result<(), GraphError> {
        // The group's rectangles occupy the first eight uint4s. The
        // shader applies each level's scale and gutter to projected bounds.
        let mut rectangles = [[0f32; 4]; cull::WIDTH];
        let mut union = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        let mut depth = [0.; cull::WIDTH];
        let mut order = [u32::MAX; cull::WIDTH];
        let [x, y, z, _] = requests.depth_plane.map(f64::from);
        for (i, range) in group.iter().enumerate() {
            order[i] = i as u32;
            if options.cull {
                let [[left, right], [bottom, top]] =
                    project_caster(requests.axes, transform, range.bounds);
                rectangles[i] = [left, bottom, right, top].map(|v| v as f32);
                union[0][0] = union[0][0].min(left);
                union[0][1] = union[0][1].max(right);
                union[1][0] = union[1][0].min(bottom);
                union[1][1] = union[1][1].max(top);
            }
            if options.sort {
                depth[i] = project_caster([[x, y, z]], transform, range.bounds)[0][0];
            }
        }
        // Ranges with more than 62 dirty tiles use the parent list. Bound
        // that fallback by these 32 ranges, not the entire merged landscape.
        let parent = if options.cull {
            projected_rectangles(requests, Some(union))
        } else {
            *whole
        };
        self.push(draw, parent);
        if options.sort {
            order[..group.len()].sort_unstable_by(|&a, &b| {
                depth[a as usize]
                    .total_cmp(&depth[b as usize])
                    .then(a.cmp(&b))
            });
        }
        let mut templates = [IndexedIndirectTemplate {
            first_index: 0,
            index_count: 0,
        }; cull::WIDTH];
        for (dst, slot) in templates.iter_mut().zip(&mut order[..group.len()]) {
            let range = group[*slot as usize];
            *dst = IndexedIndirectTemplate {
                first_index: range.first_index,
                index_count: range.index_count,
            };
            if !options.cull {
                *slot |= cull::WIDTH as u32;
            }
        }
        self.rectangles.extend_from_slice(
            rectangles
                .map(|r| r.map(f32::to_le_bytes))
                .as_flattened()
                .as_flattened(),
        );
        self.rectangles
            .extend_from_slice(order.map(u32::to_le_bytes).as_flattened());
        self.instances.push_group(
            mesh.vertices,
            mesh.indices,
            &templates[..group.len()],
            PHYSICAL_PAGES as u32,
        )
    }
}

fn bind(
    graph: &mut Graph,
    programs: &CasterPrograms,
    requests: &PageRequests,
    pages: &AssignedPages,
    material: GraphMaterial,
    lists: BufferHandle,
    index: usize,
) -> Result<RasterBindings, GraphError> {
    let buffer = |binding, handle, offset, size: usize| Binding {
        group: 0,
        binding,
        resource: BindingResource::Buffer {
            buffer: handle,
            offset: offset as u64,
            size: size as u64,
        },
    };
    let program = programs.coverage.select(&programs.caster, material)?;
    CoveragePrograms::bind(
        graph,
        program,
        material,
        &[
            buffer(0, requests.camera, 0, CAMERA_BYTES),
            buffer(2, pages.slots, 0, SLOT_BYTES),
            buffer(3, lists, index * programs.layout.list, programs.layout.list),
        ],
    )
}

// Compose the model and light transforms before taking extrema. Enclosing a
// rotated box in a world AABB first can include many unrelated fine pages.
pub(crate) fn project_caster<const N: usize>(
    axes: [[f64; 3]; N],
    transform: Transform,
    bounds: crate::pbr::Bounds,
) -> [[f64; 2]; N] {
    let columns = transform.columns();
    axes.map(|axis| {
        let mut lo = 0.;
        let mut hi = 0.;
        let mut magnitude = 0.;
        let min = bounds.min();
        let max = bounds.max();
        for (i, column) in columns.iter().enumerate() {
            let (a, b) = if i == 3 {
                (1., 1.)
            } else {
                (f64::from(min[i]), f64::from(max[i]))
            };
            let weighted = std::array::from_fn::<_, 3, _>(|j| axis[j] * f64::from(column[j]));
            let coefficient = weighted.iter().sum::<f64>();
            lo += (coefficient * a).min(coefficient * b);
            hi += (coefficient * a).max(coefficient * b);
            magnitude += a.abs().max(b.abs()) * weighted.iter().map(|v| v.abs()).sum::<f64>();
        }
        // The shader rounds both dot products in f32; include cancellation in
        // either transform when bounding the rounding error.
        let margin = magnitude * 32. * f64::from(f32::EPSILON) + f64::from(f32::MIN_POSITIVE);
        [lo - margin, hi + margin]
    })
}

pub(super) fn rectangles(
    requests: &PageRequests,
    world: Option<crate::pbr::Bounds>,
) -> [Option<[u32; 4]>; LEVELS] {
    let projected = world.map(|bounds| {
        requests.axes.map(|axis| {
            let mut lo = 0.;
            let mut hi = 0.;
            let mut magnitude = 0.;
            for (a, (min, max)) in axis
                .into_iter()
                .zip(bounds.min().into_iter().zip(bounds.max()))
            {
                let (x, y) = (a * f64::from(min), a * f64::from(max));
                lo += x.min(y);
                hi += x.max(y);
                magnitude += x.abs().max(y.abs());
            }
            let margin = magnitude * 16. * f64::from(f32::EPSILON) + f64::from(f32::MIN_POSITIVE);
            [lo - margin, hi + margin]
        })
    });
    projected_rectangles(requests, projected)
}

pub(super) fn projected_rectangles(
    requests: &PageRequests,
    projected: Option<[[f64; 2]; 2]>,
) -> [Option<[u32; 4]>; LEVELS] {
    std::array::from_fn(|level| {
        let Some(bounds) = projected else {
            return Some([0, 0, 128, 128]);
        };
        let [x, y] = std::array::from_fn(|i| {
            // Expand both axes so geometry outside the interior also fills the
            // four edges and corners. Invalidation uses this same projection.
            let scale = 25. / (1u32 << level) as f64;
            let gutter = super::GUTTER as f64 / super::PAGE_TEXELS as f64;
            [bounds[i][0] * scale - gutter, bounds[i][1] * scale + gutter]
                .map(|v| v.floor() - f64::from(requests.origins[level][i]))
        });
        if x[1] < 0. || y[1] < 0. || x[0] >= 128. || y[0] >= 128. {
            return None;
        }
        let [x0, x1] = x.map(|v| v.clamp(0., 127.) as u32);
        let [y0, y1] = y.map(|v| v.clamp(0., 127.) as u32);
        Some([x0, y0, x1 - x0 + 1, y1 - y0 + 1])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_thin_caster_keeps_its_projected_width_and_all_corners() {
        let transform =
            Transform::new([[1., 1., 0., 35.], [-1., 1., 0., -15.], [0., 0., -2., 3.]]).unwrap();
        let bounds = crate::pbr::Bounds::new([-20., -0.1, -1.], [20., 0.1, 1.]).unwrap();
        let axes = [[0.5, 0.5, 0.], [0., 0., 1.]];
        let projected = project_caster(axes, transform, bounds);
        assert!(projected[0][1] - projected[0][0] < 0.201);
        for corner in 0..8 {
            let local = std::array::from_fn(|i| {
                if corner & (1 << i) == 0 {
                    bounds.min()[i]
                } else {
                    bounds.max()[i]
                }
            });
            let world = transform.transform_point(local);
            for (axis, [lo, hi]) in axes.into_iter().zip(projected) {
                let coordinate = f64::from((0..3).map(|i| world[i] * axis[i] as f32).sum::<f32>());
                assert!((lo..=hi).contains(&coordinate));
            }
        }
    }
}
