//! Per-organ response to the environment's root-space wind sample.
use crate::Vec3;
pub mod blade;
pub mod interaction;
pub mod package;
#[cfg(feature = "renderer")]
pub mod render;

#[derive(Clone, Copy, Debug)]
pub struct Joint {
    pub root: Vec3,
    pub flexibility: f32,
    pub lag: f32,
}
impl Joint {
    pub fn slope(&self, bend: [f32; 2], seconds: f32) -> [f32; 2] {
        let phase = seconds * (5.0 + self.lag * 2.4)
            + self.root.x() * 12.
            + self.root.z() * 9.
            + self.lag * 11.;
        let ripple = phase.sin() * 0.12 + (phase * 1.61).sin() * 0.026;
        let [x, z] = bend;
        let f = self.flexibility * 0.69;
        [
            f * (x * (1. + ripple) - z * ripple),
            f * (z * (1. + ripple) + x * ripple),
        ]
    }
}

/// A local population with a common ground plane and wind anchor.
#[derive(Debug, PartialEq)]
pub struct Patch {
    pub center: [f32; 2],
    pub mesh: crate::Mesh,
}
#[derive(Debug, PartialEq)]
pub struct Level {
    pub cells: Vec<Patch>,
}
impl Level {
    pub fn triangles(&self) -> usize {
        self.cells.iter().map(|p| p.mesh.indices.len() / 3).sum()
    }
}
