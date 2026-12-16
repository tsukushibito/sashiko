//! Clip-from-world uniform shared by camera-depth and texture-feedback draws.
use crate::pbr::ViewInput;
use sashiko_renderer_core::{
    capacity::{GraphRequirements, Preparation},
    graph::{Binding, BindingResource, BufferDesc, BufferHandle, Graph, GraphError},
    program::{BindingLayout, BindingType, ShaderStages},
};

const NAME: &str = "camera projection";
pub(super) const BYTES: u64 = 64;
pub(super) const LAYOUT: BindingLayout = BindingLayout {
    group: 0,
    binding: 0,
    kind: BindingType::Uniform,
    min_size: BYTES,
    stages: ShaderStages::VERTEX,
};

pub(super) fn reserve(prep: &mut Preparation) -> Result<(), GraphError> {
    prep.reserve_buffer(BufferDesc { size: BYTES }, 1)?;
    prep.add_graph_requirements(GraphRequirements {
        resources: 1,
        passes: 1,
        accesses: 1,
        upload_bytes: BYTES as usize,
        name_bytes: 2 * NAME.len(),
        ..Default::default()
    })
}

/// Upload the clip-from-world matrix for camera-space rasterization in this graph.
pub fn camera_matrix(graph: &mut Graph, view: ViewInput) -> Result<BufferHandle, GraphError> {
    let matrix = graph.buffer(NAME, BufferDesc { size: BYTES })?;
    let bytes = view.clip_from_world().map(|col| col.map(f32::to_le_bytes));
    graph.upload_buffer(NAME, matrix, 0, bytes.as_flattened().as_flattened())?;
    Ok(matrix)
}

pub(super) fn binding(buffer: BufferHandle) -> Binding {
    Binding {
        group: LAYOUT.group,
        binding: LAYOUT.binding,
        resource: BindingResource::Buffer {
            buffer,
            offset: 0,
            size: BYTES,
        },
    }
}
