//! Art-directed opaque watercolor. All colors, including paper, are linear Rec.709.
//!
//! Use [WatercolorPipeline] with the shared `ViewRenderer<WatercolorScene<E>>`.
//! The host supplies surface meshes, optional poses, a [WatercolorMaterials] table
//! and the reviewed shader directory. The returned image is display-linear. Encode
//! it once with `SdrProgram` for display or capture, without another tone curve.
#![deny(unsafe_code)]

mod frame;
mod paint;
mod passes;
#[allow(unsafe_code)]
mod programs;
mod reflection;
mod renderer;

pub use paint::{
    ControlMap, WatercolorCamera, WatercolorLight, WatercolorMaterial, WatercolorMaterials,
    WatercolorPointLight, WatercolorPointLights, WatercolorSettings, WatercolorView,
};
pub use programs::{PlanarPrograms, WatercolorPrograms};
pub use reflection::{
    PlanarCamera, PlanarReflection, ReflectionRole, ReflectionSettings, SurfaceRipple, SurfaceWave,
};
pub use renderer::{PlanarPipeline, PlanarScene};
pub use renderer::{WatercolorPipeline, WatercolorScene};

#[cfg(test)]
mod tests;
