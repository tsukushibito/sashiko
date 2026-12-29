//! Preserve camera order and the original masked test. Draw consecutive copies of
//! the same rigid mesh in one call, with one matrix per visible surface.
use super::super::{
    ReceiverDraw, VirtualShadowPrograms,
    camera_depth::{MODEL_BYTES, MODELS},
};
use crate::{
    core::graph::{GraphCapacityKind, ImageView},
    material::GraphMaterial,
    mesh::Mesh,
    pbr::Transform,
};

// Only camera-visible, in-range surfaces are enqueued. Keep a reference
// into the frame's material table instead of copying its graph bindings.
struct Surface {
    mesh: Mesh,
    pose: Transform,
    material_slot: usize,
}

pub(crate) struct ReceiverBatch {
    limit: usize,
    surfaces: Vec<Surface>,
    draws: Vec<ReceiverDraw>,
    instances: Instances,
}

impl ReceiverBatch {
    pub(crate) fn prepare(
        prep: &mut Preparation,
        programs: &VirtualShadowPrograms,
        limit: usize,
        batch: bool,
    ) -> Result<Self, GraphError> {
        Ok(Self {
            limit,
            surfaces: Vec::with_capacity(limit),
            draws: Vec::with_capacity(limit),
            instances: Instances::prepare(prep, programs, if batch { limit } else { 0 })?,
        })
    }

    pub(crate) fn clear(&mut self) {
        self.surfaces.clear();
        self.draws.clear();
    }

    pub(crate) fn push(
        &mut self,
        mesh: Mesh,
        pose: Transform,
        material_slot: usize,
    ) -> Result<(), GraphError> {
        if self.surfaces.len() == self.limit {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::Draws,
                self.limit,
                self.limit.checked_add(1),
            ));
        }
        self.surfaces.push(Surface {
            mesh,
            pose,
            material_slot,
        });
        Ok(())
    }

    pub(crate) fn draw(
        &mut self,
        graph: &mut Graph,
        programs: &VirtualShadowPrograms,
        camera: BufferHandle,
        extent: [u32; 2],
        materials: &[GraphMaterial],
    ) -> Result<ImageView, GraphError> {
        self.instances.append(
            graph,
            programs,
            camera,
            &self.surfaces,
            materials,
            &mut self.draws,
        )?;
        programs.draw_camera_depth(graph, extent, &self.draws)
    }
}
use crate::{
    core::{
        capacity::{GraphRequirements, Preparation, WorkingSet},
        graph::{
            Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError, RasterConstants,
            RasterDraw, SampleCount,
        },
        program::RasterPipelineRequest,
    },
    material::AlphaMode,
    passes::{pbr::CoveragePrograms, projection},
    pbr::PbrVertex,
};

const NAME: &str = "virtual shadow receiver transforms";
const PAGE: BufferDesc = BufferDesc { size: MODEL_BYTES };
const MIN_RUN: usize = 3;
type Model = [[u8; 4]; 12];
const _: () = assert!(size_of::<[Model; MODELS]>() as u64 == MODEL_BYTES);

struct Instances(Vec<Model>);

fn compatible(a: &Surface, b: &Surface, materials: &[GraphMaterial]) -> bool {
    a.material_slot == b.material_slot
        && materials[a.material_slot].compiled().is_none()
        && materials[a.material_slot].alpha_mode() != AlphaMode::Blend
        && a.mesh.vertices == b.mesh.vertices
        && a.mesh.indices == b.mesh.indices
        && a.mesh.first_index == b.mesh.first_index
        && a.mesh.index_count == b.mesh.index_count
        && a.mesh.vertex_stride == PbrVertex::STRIDE
        && b.mesh.vertex_stride == PbrVertex::STRIDE
        && a.pose.camera_depth_controls() == b.pose.camera_depth_controls()
}

impl Instances {
    fn prepare(
        prep: &mut Preparation,
        programs: &VirtualShadowPrograms,
        limit: usize,
    ) -> Result<Self, GraphError> {
        if limit < MIN_RUN {
            return Ok(Self(Vec::new()));
        }
        // One 5-binding, 3-word draw replaces at least three 4-binding, 14-word
        // draws. The original pass budget covers all graph operands. Only the
        // new layout's native binding pool and the page uploads are additional.
        let pages = limit.div_ceil(MODELS);
        let bytes = pages
            .checked_mul(MODEL_BYTES as usize)
            .ok_or_else(|| GraphError::invalid_input("receiver transform capacity overflow"))?;
        prep.reserve_buffer(PAGE, pages)?;
        prep.add_requirements(
            GraphRequirements {
                resources: pages,
                passes: pages,
                accesses: pages,
                upload_bytes: bytes,
                name_bytes: 2 * NAME.len() * pages,
                ..Default::default()
            },
            WorkingSet {
                raster: &[RasterPipelineRequest {
                    binding_sets: Some(limit / MIN_RUN),
                    program: programs.camera_instances.clone(),
                    sample_count: SampleCount::X1,
                }],
                ..Default::default()
            },
        )?;
        Ok(Self(Vec::with_capacity(MODELS)))
    }

    fn append(
        &mut self,
        graph: &mut Graph,
        programs: &VirtualShadowPrograms,
        camera: BufferHandle,
        surfaces: &[Surface],
        materials: &[GraphMaterial],
        draws: &mut Vec<ReceiverDraw>,
    ) -> Result<(), GraphError> {
        let batch = self.0.capacity() != 0;
        for page in surfaces.chunks(MODELS) {
            self.0.clear();
            let mut buffer = None;
            for group in page.chunk_by(|a, b| batch && compatible(a, b, materials)) {
                if group.len() < MIN_RUN {
                    for s in group {
                        if let Some(draw) = programs.bind_receiver(
                            graph,
                            camera,
                            s.mesh,
                            s.pose,
                            materials[s.material_slot],
                        )? {
                            draws.push(draw);
                        }
                    }
                    continue;
                }
                let handle = match buffer {
                    Some(h) => h,
                    None => {
                        let h = graph.buffer(NAME, PAGE)?;
                        buffer = Some(h);
                        h
                    }
                };
                let first = self.0.len() as u32;
                for surface in group {
                    let rows = surface.pose.model_key();
                    self.0.push(std::array::from_fn(|i| {
                        rows.as_flattened()[i].to_le_bytes()
                    }));
                }
                let s = &group[0];
                let [flags, morph] = s.pose.camera_depth_controls();
                let program = &programs.camera_instances;
                let models = Binding {
                    group: 0,
                    binding: 2,
                    resource: BindingResource::Buffer {
                        buffer: handle,
                        offset: 0,
                        size: MODEL_BYTES,
                    },
                };
                let bindings = CoveragePrograms::bind(
                    graph,
                    program,
                    materials[s.material_slot],
                    &[projection::binding(camera), models],
                )?;
                draws.push(ReceiverDraw {
                    program: program.clone(),
                    draw: RasterDraw {
                        vertices: s.mesh.vertices,
                        indices: s.mesh.indices,
                        first_index: s.mesh.first_index,
                        index_count: s.mesh.index_count,
                        instance_count: group.len() as u32,
                        secondary_vertices: None,
                        bindings: Some(bindings),
                        parameters: RasterConstants::new(&[first, flags, morph])?,
                    },
                });
            }
            if let Some(h) = buffer {
                self.0.resize(MODELS, [[0; 4]; 12]);
                graph.upload_buffer(NAME, h, 0, self.0.as_flattened().as_flattened())?;
            }
        }
        #[cfg(feature = "frame-profiling")]
        {
            use crate::core::profiling::trace;
            trace::count("virtual_shadow.receiver_draws", draws.len() as u64);
            trace::count(
                "virtual_shadow.receivers",
                draws.iter().map(|d| d.draw.instance_count as u64).sum(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
