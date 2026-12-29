//! Common preparation and frame operations for the standard PBR techniques.

use crate::core::{
    capacity::Preparation,
    graph::{Graph, GraphError, ImageHandle, SampleCount},
};

use crate::{
    passes::{output::OutputImages, pbr::forward_plus::TileCulling},
    pbr::{Bounds, Environment, PreparedView, SceneLimits, Sun, ViewInput},
    techniques::{FrameImages, PbrConfig, PbrDrawInput, SceneImages, forward_plus},
};

/// Select the standard PBR technique at preparation time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "profile-serde",
    derive(serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum Technique {
    #[default]
    ForwardPlus,
    /// Native single-sample visibility IDs, compute shading and forward overlays.
    VisibilityBuffer,
}

impl std::str::FromStr for Technique {
    type Err = &'static str;
    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "forward-plus" => Ok(Self::ForwardPlus),
            "visibility-buffer" => Ok(Self::VisibilityBuffer),
            _ => Err("expected forward-plus or visibility-buffer"),
        }
    }
}
impl Technique {
    /// Stable command-line spelling for examples and capture reports.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ForwardPlus => "forward-plus",
            Self::VisibilityBuffer => "visibility-buffer",
        }
    }
    pub const fn supports_samples(self, samples: SampleCount) -> bool {
        match self {
            Self::ForwardPlus => true,
            Self::VisibilityBuffer => matches!(samples, SampleCount::X1),
        }
    }

    /// Whether the standard scene output includes a sampleable D32 depth image.
    pub const fn provides_scene_depth(self, samples: SampleCount) -> bool {
        self.supports_samples(samples) && matches!(samples, SampleCount::X1)
    }
}

/// Both techniques share the raster drawing and output stages.
pub struct GeometryPipeline {
    technique: Technique,
    recipe: forward_plus::Prepared,
}

/// Programs selected by the application for one standard geometry technique.
#[derive(Clone, Debug, Default)]
pub enum GeometryPrograms {
    /// Resolve the configured technique from the scene's library in StandardPipeline.
    /// Standalone geometry recipes default to Forward+. Explicit variants stay exact.
    #[default]
    Standard,
    ForwardPlus(Option<TileCulling>),
    VisibilityBuffer(Option<TileCulling>),
}

impl GeometryPrograms {
    pub fn metadata(technique: Technique, point_lights: bool) -> Self {
        Self::for_technique(technique, point_lights.then(TileCulling::metadata))
    }

    fn for_technique(technique: Technique, culling: Option<TileCulling>) -> Self {
        match technique {
            Technique::ForwardPlus => Self::ForwardPlus(culling),
            Technique::VisibilityBuffer => Self::VisibilityBuffer(culling),
        }
    }

    pub fn import(
        technique: Technique,
        format: crate::shader_assets::ShaderFormat,
        point_lights: bool,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, Box<dyn std::error::Error>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let culling = if point_lights {
            Some(TileCulling::import(format, &read(TileCulling::MODULE)?)?)
        } else {
            None
        };
        Ok(Self::for_technique(technique, culling))
    }
}

impl GeometryPipeline {
    pub fn new(
        programs: GeometryPrograms,
        config: PbrConfig,
        limits: SceneLimits,
    ) -> Result<Self, GraphError> {
        let (technique, culling) = match programs {
            GeometryPrograms::Standard => (
                Technique::ForwardPlus,
                (limits.max_local_lights > 0)
                    .then(|| config.shader_assets.tile_culling())
                    .transpose()?,
            ),
            GeometryPrograms::ForwardPlus(culling) => (Technique::ForwardPlus, culling),
            GeometryPrograms::VisibilityBuffer(culling) => (Technique::VisibilityBuffer, culling),
        };
        let mut config = config;
        if technique == Technique::VisibilityBuffer {
            if !technique.supports_samples(config.samples) {
                return Err(GraphError::invalid_input(
                    "Visibility Buffer requires one sample",
                ));
            }
            config.depth_prepass = false;
        }
        let mut recipe = forward_plus::prepare_with_culling(config, limits, culling)?;
        if technique == Technique::VisibilityBuffer {
            recipe.common.enable_visibility()?;
        }
        Ok(Self { technique, recipe })
    }

    /// Allocate per-view rectangle history from this recipe's prepared light capacity.
    pub fn rect_shadow_history(&self) -> crate::pbr::RectShadowHistory {
        crate::pbr::RectShadowHistory::new(self.recipe.common.limits.max_shadowed_rect_lights)
    }

    pub const fn technique(&self) -> Technique {
        self.technique
    }

    pub fn preparation(&self) -> &Preparation {
        self.recipe.common.preparation()
    }

    pub(crate) fn prime_receivers(
        &mut self,
        graph: &mut Graph,
        frame: &mut PbrDrawInput<'_>,
    ) -> Result<crate::core::graph::ImageView, GraphError> {
        let depth = self.recipe.common.prime_receivers(graph, frame)?;
        let view = graph.image_view(depth.image, 0, 0)?;
        frame.receivers = Some(depth);
        Ok(view)
    }

    /// Complete the dedicated, single-sample VSM receiver image with
    /// procedural strips, which have no ordinary mesh receiver draw.
    pub(crate) fn append_meadow_receivers(
        &mut self,
        graph: &mut Graph,
        frame: &PbrDrawInput<'_>,
        depth: crate::core::graph::ImageView,
    ) -> Result<(), GraphError> {
        self.recipe
            .common
            .append_meadow_receivers(graph, frame, depth)
    }

    pub fn prepare_view(
        &self,
        view: ViewInput,
        sun: Sun,
        bounds: impl Into<Option<Bounds>>,
        environment: Environment,
    ) -> Result<PreparedView, GraphError> {
        self.recipe
            .common
            .prepare_view(view, sun, bounds, environment)
    }

    /// Collect contributing world-space proxies into this view's tile lists.
    pub fn set_indirect_shadows(
        &mut self,
        graph: &mut Graph,
        view: &mut PreparedView,
        volume: &crate::pbr::BakedLighting,
        blend: f32,
        capsules: &[crate::pbr::ShadowCapsule],
    ) -> Result<(), GraphError> {
        if !(0.0..=1.0).contains(&blend) {
            return Err(GraphError::invalid_input("invalid indirect shadow blend"));
        }
        let recipe = &mut self.recipe.common;
        if capsules.is_empty() || view.shadow_mode == crate::pbr::IndirectShadowMode::Off {
            view.shadow_view = None;
            #[cfg(feature = "memory-profiling")]
            if let Some(workspace) = &mut recipe.shadow_workspace {
                workspace.stats = Default::default();
            }
        } else {
            let workspace = recipe
                .shadow_workspace
                .as_mut()
                .ok_or_else(|| GraphError::invalid_input("indirect shadows were not prepared"))?;
            view.shadow_view = workspace.upload(graph, view, volume, blend, capsules)?;
            view.shadow_limit = recipe.limits.max_indirect_shadow_capsules;
            view.shadow_light_tail = workspace.light_tail;
        }
        Ok(())
    }
    #[cfg(feature = "memory-profiling")]
    pub fn indirect_shadow_stats(&self) -> crate::pbr::ShadowTileStats {
        self.recipe
            .common
            .shadow_workspace
            .as_ref()
            .map(|workspace| workspace.stats)
            .unwrap_or_default()
    }
    /// Declare the scene and return linear HDR for further processing.
    pub fn draw_hdr(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
    ) -> Result<SceneImages, GraphError> {
        self.recipe.add_scene(graph, frame)
    }

    /// Declare the standard output stage after scene rendering and any
    /// application HDR passes.
    pub fn write_output(
        &self,
        graph: &mut Graph,
        hdr: ImageHandle,
        exposure: f32,
    ) -> Result<OutputImages, GraphError> {
        self.recipe.common.add_output(graph, hdr, exposure)
    }

    /// Declare scene drawing and the standard output stage. Discard the
    /// frame Graph if a declaration fails.
    pub fn add_scene_and_sdr_output(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
        exposure: f32,
    ) -> Result<FrameImages, GraphError> {
        self.recipe.add_scene_and_sdr_output(graph, frame, exposure)
    }
}
