//! Art-directed opaque watercolor. All colors, including paper, are linear Rec.709.
//!
//! Use [WatercolorPipeline] with the shared `ViewRenderer<WatercolorScene<E>>`.
//! The host supplies surface meshes, optional poses, a [WatercolorMaterials] table
//! and the reviewed shader directory. The returned image is display-linear. Encode
//! it once with `SdrProgram` for display or capture, without another tone curve.
#![deny(unsafe_code)]

mod detail;
pub use detail::NearShadow;
pub use programs::{ContactProgram, DetailPrograms, SheetFinish};
mod cache;
mod frame;
mod indirect;
pub use indirect::{BounceView, Indirect};
mod paint;
pub use paint::LightCurve;
mod passes;
pub use passes::{CapsuleLighting, Footprint};
#[allow(unsafe_code)]
mod programs;
/// Diagnostic views for DetailPrograms::inspection.
/// Do not composite a planar mirror, user interface or transfer function over
/// the linear target. White contact and shadow outputs mean unoccluded.
#[repr(u8)]
#[derive(Clone, Copy, Debug)]
pub enum LightStudy {
    Gray = 1,
    Albedo,
    Direct,
    Shadows,
    Lights,
    Indirect,
    Contact,
}
impl LightStudy {
    pub fn apply(self, settings: &mut WatercolorSettings, coarse_only: bool) {
        settings.view = WatercolorView::Wash;
        settings.paper = [0.; 3];
        settings.paper_scale = self as u8 as f32 * 0.5;
        settings.tremor = f32::from(coarse_only);
    }
}
mod reflection;
mod renderer;

pub use paint::{
    ControlMap, WatercolorCamera, WatercolorLight, WatercolorMaterial, WatercolorMaterials,
    WatercolorPointLight, WatercolorPointLights, WatercolorSettings, WatercolorView,
};
pub use programs::{BatchPrograms, PlanarPrograms, WatercolorPrograms};
pub use reflection::{
    PlanarCamera, PlanarReflection, ReflectionRole, ReflectionSettings, SurfaceRipple, SurfaceWave,
};
pub use renderer::{BatchPipeline, PlanarPipeline, PlanarScene};
pub use renderer::{WatercolorPipeline, WatercolorScene};

#[cfg(test)]
mod tests;
