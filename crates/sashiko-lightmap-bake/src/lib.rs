//! Offline static diffuse lightmap baking for Sashiko.
#[cfg(feature = "vulkan")]
mod atlas;
#[cfg(feature = "vulkan")]
pub use atlas::{Chart, Layout};
#[cfg(feature = "vulkan")]
mod transport;
pub use sashiko_lighting_bake::SurfaceSample;
#[cfg(feature = "vulkan")]
pub use transport::{Lightmap as UniformLightmap, bake_uniform, sample_points};
#[cfg(feature = "vulkan")]
mod budget;
#[cfg(feature = "vulkan")]
pub use budget::{
    Allocation, BakeOptions, BudgetLightmap, DrawFace, DrawVertex, ExtraSites,
    InsufficientTextureBudget, SceneBaker, SurfaceCriteria, SurfacePacking, SurfacePlan,
    SurfaceTargetReport, bake,
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// World-space opaque triangles with constant, linear Lambertian material.
/// Emission is radiance on both sides, matching the reference fixtures.
pub struct Mesh {
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub diffuse: [f32; 3],
    pub emission: [f32; 3],
}
