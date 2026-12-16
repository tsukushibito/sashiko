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

pub(crate) fn tangent_frame(n: Vec3, du: Vec3, sign: f32) -> [f32; 4] {
    let t = du - n * n.dot(du);
    let t = if t.dot(t) < 1e-8 {
        radial(n, 0.)
    } else {
        t.normalize_or_zero()
    };
    [t.x(), t.y(), t.z(), sign]
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// Transport a radial basis about an axis, including vertical trunks.
pub(crate) fn radial(axis: Vec3, angle: f32) -> Vec3 {
    let reference = if axis.x().abs() < 0.95 {
        Vec3::X
    } else {
        Vec3::Z
    };
    let v = axis.cross(reference).normalize_or_zero();
    let u = v.cross(axis);
    u * angle.cos() + v * angle.sin()
}
