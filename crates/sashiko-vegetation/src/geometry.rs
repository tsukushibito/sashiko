//! Shared surface data and local frames for trees and herbs.
use crate::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv: [f32; 2],
    /// Increasing U projected onto the shading plane, and bitangent sign.
    pub tangent: [f32; 4],
    /// Height-weighted sway and higher-frequency motion.
    pub wind: [f32; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}
