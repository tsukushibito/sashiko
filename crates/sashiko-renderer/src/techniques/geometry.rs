//! Common preparation and frame operations for the standard PBR techniques.

use crate::passes::pbr::deferred::GBuffer;
use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{Graph, GraphError, ImageHandle, SampleCount},
};

use crate::{
    passes::{
        output::OutputImages,
        pbr::{deferred::DeferredPrograms, forward_plus::TileCulling},
    },
    pbr::{Bounds, Environment, PreparedView, SceneLimits, Sun, ViewInput},
    techniques::{
        FrameImages, PbrConfig, PbrDrawInput, SceneImages, deferred, forward, forward_plus,
    },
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
    /// Native single-sample visibility IDs, compute shading and forward overlays.
    VisibilityBuffer,
}

impl std::str::FromStr for Technique {
    type Err = &'static str;
    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "forward" => Ok(Self::Forward),
            "forward-plus" => Ok(Self::ForwardPlus),
            "deferred" => Ok(Self::Deferred),
            "visibility-buffer" => Ok(Self::VisibilityBuffer),
            _ => Err("expected forward, forward-plus, deferred or visibility-buffer"),
        }
    }
}
impl Technique {
    /// Stable command-line spelling for examples and capture reports.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::ForwardPlus => "forward-plus",
            Self::Deferred => "deferred",
            Self::VisibilityBuffer => "visibility-buffer",
        }
    }
    pub const fn supports_samples(self, samples: SampleCount) -> bool {
        match self {
            Self::Forward | Self::ForwardPlus => true,
            Self::Deferred | Self::VisibilityBuffer => matches!(samples, SampleCount::X1),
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
    Forward(forward::Prepared),
    ForwardPlus(forward::Prepared),
    Deferred(deferred::Prepared),
    VisibilityBuffer(forward::Prepared),
}

/// Programs selected by the application for one standard geometry technique.
#[derive(Clone, Debug, Default)]
pub enum GeometryPrograms {
    /// Resolve the configured technique from the scene's library in StandardPipeline.
    /// Standalone geometry recipes default to Forward+. Explicit variants stay exact.
    #[default]
    Standard,
    Forward,
    ForwardPlus(Option<TileCulling>),
    Deferred(DeferredPrograms),
    VisibilityBuffer(Option<TileCulling>),
}

impl GeometryPrograms {
    pub fn metadata(technique: Technique, point_lights: bool) -> Self {
        match technique {
            Technique::Forward => Self::Forward,
            Technique::ForwardPlus => Self::ForwardPlus(point_lights.then(TileCulling::metadata)),
            Technique::VisibilityBuffer => {
                Self::VisibilityBuffer(point_lights.then(TileCulling::metadata))
            }
            Technique::Deferred => Self::Deferred(DeferredPrograms::metadata(point_lights)),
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
                Some(TileCulling::import(format, &read(TileCulling::MODULE)?)?)
            } else {
                None
            }),
            Technique::VisibilityBuffer => Self::VisibilityBuffer(if point_lights {
                Some(TileCulling::import(format, &read(TileCulling::MODULE)?)?)
            } else {
                None
            }),
            Technique::Deferred => {
                Self::Deferred(DeferredPrograms::import(format, point_lights, read)?)
            }
        })
    }
}

impl GeometryPipeline {
    pub fn new(
        programs: GeometryPrograms,
        config: PbrConfig,
        limits: SceneLimits,
    ) -> Result<Self, GraphError> {
        match programs {
            GeometryPrograms::Standard => {
                let culling = (limits.max_local_lights > 0)
                    .then(|| config.shader_assets.tile_culling())
                    .transpose()?;
                forward_plus::prepare(config, limits, culling).map(Self::ForwardPlus)
            }
            GeometryPrograms::Forward => forward::prepare(config, limits).map(Self::Forward),
            GeometryPrograms::ForwardPlus(culling) => {
                forward_plus::prepare(config, limits, culling).map(Self::ForwardPlus)
            }
            GeometryPrograms::VisibilityBuffer(culling) => {
                if config.samples != SampleCount::X1 {
                    return Err(GraphError::invalid_input(
                        "Visibility Buffer requires one sample",
                    ));
                }
                let mut recipe = forward_plus::prepare(
                    PbrConfig {
                        depth_prepass: false,
                        ..config
                    },
                    limits,
                    culling,
                )?;
                recipe.common.enable_visibility()?;
                Ok(Self::VisibilityBuffer(recipe))
            }
            GeometryPrograms::Deferred(programs) => {
                deferred::prepare(config, limits, programs).map(Self::Deferred)
            }
        }
    }

    fn common(&self) -> &super::scene::PreparedScene {
        match self {
            Self::Forward(recipe) => &recipe.common,
            Self::ForwardPlus(recipe) | Self::VisibilityBuffer(recipe) => &recipe.common,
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
            Self::VisibilityBuffer(_) => Technique::VisibilityBuffer,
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
            GeometryPipeline::Forward(recipe)
            | GeometryPipeline::ForwardPlus(recipe)
            | GeometryPipeline::VisibilityBuffer(recipe) => &mut recipe.common,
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
            Self::Forward(recipe) | Self::ForwardPlus(recipe) | Self::VisibilityBuffer(recipe) => {
                recipe.add_scene(graph, frame)
            }
            Self::Deferred(recipe) => recipe.add_scene(graph, frame),
        }
    }

    pub(crate) fn draw_hdr_with_gbuffer(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
        consume: impl FnOnce(&mut Graph, GBuffer) -> Result<(), GraphError>,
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
            Self::Forward(recipe) | Self::ForwardPlus(recipe) | Self::VisibilityBuffer(recipe) => {
                recipe.add_scene_and_sdr_output(graph, frame, exposure)
            }
            Self::Deferred(recipe) => recipe.add_scene_and_sdr_output(graph, frame, exposure),
        }
    }
}
