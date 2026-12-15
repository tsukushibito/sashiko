//! Common preparation and frame operations for the standard PBR techniques.

use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{Graph, GraphError, ImageHandle, SampleCount},
};

use crate::{passes::output::OutputImages, pbr_deferred, pbr_forward, pbr_forward_plus};

use crate::pbr::{
    Bounds, Config, Environment, FrameImages, PbrDrawInput, PreparedView, SceneImages, SceneLimits,
    Sun, ViewInput,
};

/// Select the standard PBR technique at preparation time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "shader-planning",
    derive(serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum Technique {
    Forward,
    #[default]
    ForwardPlus,
    Deferred,
}

impl Technique {
    pub const fn supports_samples(self, samples: SampleCount) -> bool {
        match self {
            Self::Forward | Self::ForwardPlus => true,
            Self::Deferred => matches!(samples, SampleCount::X1),
        }
    }

    /// Whether the standard scene output includes a sampleable D32 depth image.
    pub const fn provides_scene_depth(self, samples: SampleCount) -> bool {
        self.supports_samples(samples) && matches!(samples, SampleCount::X1)
    }

    pub const fn provides_gbuffer(self) -> bool {
        matches!(self, Self::Deferred)
    }
}

/// A standard PBR recipe with a common frame API. Construct it from a
/// [`GeometryPrograms`], or supply a specialized Forward recipe via its variant.
pub enum GeometryPipeline {
    Forward(pbr_forward::Prepared),
    ForwardPlus(pbr_forward_plus::Prepared),
    Deferred(pbr_deferred::Prepared),
}

/// Programs selected by the application for one standard geometry technique.
#[derive(Clone, Debug, Default)]
pub enum GeometryPrograms {
    /// Select Forward+ from the scene's PBR library. Only a nonzero local
    /// light capacity needs the tile kernel. Explicit variants stay exact.
    #[default]
    Standard,
    Forward,
    ForwardPlus(Option<pbr_forward_plus::TileCulling>),
    Deferred(pbr_deferred::passes::DeferredPrograms),
}

impl GeometryPrograms {
    pub fn metadata(technique: Technique, point_lights: bool) -> Self {
        match technique {
            Technique::Forward => Self::Forward,
            Technique::ForwardPlus => {
                Self::ForwardPlus(point_lights.then(pbr_forward_plus::TileCulling::metadata))
            }
            Technique::Deferred => Self::Deferred(
                pbr_deferred::passes::DeferredPrograms::metadata(point_lights),
            ),
        }
    }

    pub fn import(
        technique: Technique,
        format: crate::shader_assets::ShaderFormat,
        point_lights: bool,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, Box<dyn std::error::Error>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(match technique {
            Technique::Forward => Self::Forward,
            Technique::ForwardPlus => Self::ForwardPlus(if point_lights {
                use pbr_forward_plus::TileCulling;
                Some(TileCulling::import(format, &read(TileCulling::MODULE)?)?)
            } else {
                None
            }),
            Technique::Deferred => Self::Deferred(pbr_deferred::passes::DeferredPrograms::import(
                format,
                point_lights,
                read,
            )?),
        })
    }
}

impl GeometryPipeline {
    pub fn new(
        programs: GeometryPrograms,
        config: Config,
        limits: SceneLimits,
    ) -> Result<Self, GraphError> {
        match programs {
            GeometryPrograms::Standard => {
                let culling = (limits.max_local_lights > 0)
                    .then(|| config.shader_assets.tile_culling())
                    .transpose()?;
                pbr_forward_plus::prepare(config, limits, culling).map(Self::ForwardPlus)
            }
            GeometryPrograms::Forward => pbr_forward::prepare(config, limits).map(Self::Forward),
            GeometryPrograms::ForwardPlus(culling) => {
                pbr_forward_plus::prepare(config, limits, culling).map(Self::ForwardPlus)
            }
            GeometryPrograms::Deferred(programs) => {
                pbr_deferred::prepare(config, limits, programs).map(Self::Deferred)
            }
        }
    }

    pub(crate) fn common(&self) -> &crate::pbr::scene::PreparedScene {
        match self {
            Self::Forward(recipe) => &recipe.common,
            Self::ForwardPlus(recipe) => &recipe.common,
            Self::Deferred(recipe) => &recipe.common,
        }
    }

    /// Allocate per-view rectangle history from this recipe's prepared light capacity.
    pub fn rect_shadow_history(&self) -> crate::pbr::RectShadowHistory {
        crate::pbr::RectShadowHistory::new(self.common().limits.max_shadowed_rect_lights)
    }

    pub const fn technique(&self) -> Technique {
        match self {
            Self::Forward(_) => Technique::Forward,
            Self::ForwardPlus(_) => Technique::ForwardPlus,
            Self::Deferred(_) => Technique::Deferred,
        }
    }

    pub fn preparation(&self) -> &Preparation {
        self.common().preparation()
    }

    pub fn prepare_view(
        &self,
        view: ViewInput,
        sun: Sun,
        bounds: impl Into<Option<Bounds>>,
        environment: Environment,
    ) -> Result<PreparedView, GraphError> {
        self.common().prepare_view(view, sun, bounds, environment)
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
        let recipe = match self {
            GeometryPipeline::Forward(recipe) | GeometryPipeline::ForwardPlus(recipe) => {
                &mut recipe.common
            }
            GeometryPipeline::Deferred(recipe) => &mut recipe.common,
        };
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
        self.common()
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
        match self {
            Self::Forward(recipe) | Self::ForwardPlus(recipe) => recipe.add_scene(graph, frame),
            Self::Deferred(recipe) => recipe.add_scene(graph, frame),
        }
    }

    pub(super) fn draw_hdr_with_gbuffer(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
        consume: impl FnOnce(&mut Graph, crate::pbr::GBuffer) -> Result<(), GraphError>,
    ) -> Result<SceneImages, GraphError> {
        let Self::Deferred(recipe) = self else {
            return Err(GraphError::invalid_input(
                "G-buffer access requires Deferred",
            ));
        };
        recipe.add_scene_with_gbuffer(graph, frame, consume)
    }

    /// Declare the standard output stage after scene rendering and any
    /// application HDR passes.
    pub fn write_output(
        &self,
        graph: &mut Graph,
        hdr: ImageHandle,
        exposure: f32,
    ) -> Result<OutputImages, GraphError> {
        self.common().add_output(graph, hdr, exposure)
    }

    /// Declare scene drawing and the standard output stage. Discard the
    /// frame Graph if a declaration fails.
    pub fn add_scene_and_sdr_output(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
        exposure: f32,
    ) -> Result<FrameImages, GraphError> {
        match self {
            Self::Forward(recipe) | Self::ForwardPlus(recipe) => {
                recipe.add_scene_and_sdr_output(graph, frame, exposure)
            }
            Self::Deferred(recipe) => recipe.add_scene_and_sdr_output(graph, frame, exposure),
        }
    }
}
