//! Metadata for inspecting the same raster choices used by the renderer.
//! No module resolution, I/O or compiled shader registration is required.
use super::{PbrShaderAssets, occlusion, visibility};
use crate::{
    core::{capacity::Preparation, graph::GraphError, program::BindingLayout},
    passes::post::PostProcessProfile,
    pbr::{SceneLimits, instances::InstanceTier},
};

/// Raster variants selected without allocating a runtime stage library.
#[derive(Default)]
pub struct RasterInventory(PbrShaderAssets);

impl RasterInventory {
    pub const OCCLUSION: [&'static str; 5] = occlusion::MODULES;

    pub fn new(fog: bool) -> Self {
        let mut inventory = Self::default();
        inventory.0.fog = fog;
        inventory
    }

    pub fn post(&mut self, profile: &PostProcessProfile) -> impl Iterator<Item = &'static str> {
        let (surfaces, modules) = profile.modules();
        self.0.set_surfaces(surfaces);
        modules
    }

    pub fn enable_quality_capture(&mut self) -> Result<(), GraphError> {
        if self.0.surfaces != 2 {
            return Err(GraphError::invalid_input(
                "quality capture requires AO surfaces",
            ));
        }
        self.0.quality_capture = true;
        Ok(())
    }

    pub fn check_character_support(&self) -> Result<(), GraphError> {
        self.0.check_character_support()
    }

    /// A representative page selects the same tier without reserving a scene.
    pub fn transform_records(limit: usize) -> Result<usize, GraphError> {
        Ok(InstanceTier::for_limit(limit)?.map_or(0, |tier| tier.records()))
    }

    pub fn visibility(&self, limits: SceneLimits) -> impl Iterator<Item = String> {
        visibility::modules(visibility::Planes::for_assets(&self.0), limits)
    }

    pub fn world_visibility(&self) -> [String; 3] {
        visibility::world_modules(visibility::Planes::for_assets(&self.0))
    }

    pub fn visit_raster_modules(
        &self,
        plan: &Preparation,
        visit: impl FnMut(&str, String, &[BindingLayout], bool),
    ) {
        self.0.visit_raster_modules(plan, visit);
    }
}
