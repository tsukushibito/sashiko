//! Vertex-color inputs for the built-in mesh program.
use sashiko_renderer_core::{
    geometry::GeometryData, graph::GraphError, program::ManagedRasterProgram,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Linear RGBA; no implicit sRGB decoding is performed.
    pub color: [f32; 4],
}

/// Encode finite vertex colors and positions for the built-in mesh program.
pub fn mesh_data(vertices: &[Vertex], indices: &[u32]) -> Result<GeometryData, GraphError> {
    let mut bytes = Vec::with_capacity(
        vertices
            .len()
            .checked_mul(ManagedRasterProgram::MESH_VERTEX_STRIDE as usize)
            .ok_or_else(|| GraphError::invalid_input("vertex byte size overflow"))?,
    );
    for vertex in vertices {
        for value in vertex.position.iter().chain(&vertex.color) {
            if !value.is_finite() {
                return Err(GraphError::invalid_input(
                    "mesh vertex components must be finite",
                ));
            }
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    GeometryData::new(ManagedRasterProgram::MESH_VERTEX_STRIDE, &bytes, indices)
}
