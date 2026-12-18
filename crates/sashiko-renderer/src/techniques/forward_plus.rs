//! Forward+ with directional shadows and HDR output.
//!
//! Prepare the recipe before creating the Renderer. To insert an HDR pass,
//! call the scene and output stages separately.

use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{Graph, GraphError, ImageHandle, SampleCount},
    program::ManagedRasterProgram,
};

use crate::{
    passes::{
        output::OutputImages,
        pbr::{ForwardPass, ForwardPrograms, forward_plus::TileCulling},
    },
    pbr::{Bounds, Environment, PreparedView, SceneLimits, Sun, ViewInput},
    techniques::{
        FrameImages, PbrDrawInput, SceneImages,
        scene::{DrawMode, PreparedScene},
    },
};

use super::PbrConfig;
pub use super::raster::add_scene_passes;

/// Prepared Forward programs, frame capacity and PBR scratch.
pub struct Prepared {
    pub(super) common: PreparedScene,
}

pub fn prepare(config: PbrConfig, limits: SceneLimits) -> Result<Prepared, GraphError> {
    let culling = (limits.max_local_lights > 0)
        .then(|| config.shader_assets.tile_culling())
        .transpose()?;
    prepare_with_culling(config, limits, culling)
}

pub(super) fn prepare_with_culling(
    config: PbrConfig,
    limits: SceneLimits,
    culling: Option<TileCulling>,
) -> Result<Prepared, GraphError> {
    Ok(Prepared {
        common: PreparedScene::new(
            config,
            limits,
            ForwardPrograms::default(),
            DrawMode::Indirect,
            culling,
        )?,
    })
}

/// Prepare raster-only 1× with custom programs for ordinary indexed draws.
pub fn prepare_with_programs(
    config: PbrConfig,
    limits: SceneLimits,
    programs: ForwardPrograms,
) -> Result<Prepared, GraphError> {
    if config.samples != SampleCount::X1 {
        return Err(GraphError::invalid_input("custom PBR programs require 1×"));
    }
    for (actual, pass) in [
        (&programs.opaque, ForwardPass::Opaque),
        (&programs.blend, ForwardPass::Blend),
        (&programs.shadow, ForwardPass::Shadow),
    ] {
        validate_program(actual, &pass.metadata())?;
    }
    Ok(Prepared {
        common: PreparedScene::new(config, limits, programs, DrawMode::Direct, None)?,
    })
}

fn validate_program(
    actual: &ManagedRasterProgram,
    expected: &ManagedRasterProgram,
) -> Result<(), GraphError> {
    let actual = actual.descriptor();
    let expected = expected.descriptor();
    if actual.vertex_stride != expected.vertex_stride
        || actual.vertex_attributes != expected.vertex_attributes
        || actual.parameters != expected.parameters
        || actual.bindings != expected.bindings
        || actual.binding_bytes != expected.binding_bytes
        || actual.sampling_pairs != expected.sampling_pairs
        || actual.color_outputs != expected.color_outputs
        || actual.blend != expected.blend
        || actual.depth != expected.depth
    {
        return Err(GraphError::invalid_input(
            "Program ABI is incompatible with its PBR raster role",
        ));
    }
    Ok(())
}

impl Prepared {
    pub fn preparation(&self) -> &Preparation {
        self.common.preparation()
    }

    /// Calculate view and cascade projections before selecting draws.
    pub fn prepare_view(
        &self,
        view: ViewInput,
        sun: Sun,
        bounds: Bounds,
        environment: Environment,
    ) -> Result<PreparedView, GraphError> {
        self.common.prepare_view(view, sun, bounds, environment)
    }

    /// Build shadows, scene and SDR output. Missing output or invalid exposure
    /// is rejected before declaring any work. For later declaration failures,
    /// discard this frame's Graph and start the next attempt with a reset Graph.
    pub fn add_scene_and_sdr_output(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
        exposure: f32,
    ) -> Result<FrameImages, GraphError> {
        let (output, exposure) = self.common.checked_output(exposure)?;
        let output = output.clone();
        let scene = self.add_scene(graph, frame)?;
        let output =
            output.append_validated(graph, graph.image_view(scene.hdr, 0, 0)?, exposure)?;
        Ok(scene.with_sdr(output.sdr))
    }

    /// Build the scene and return resolved HDR for further processing.
    pub fn add_scene(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
    ) -> Result<SceneImages, GraphError> {
        let PbrConfig {
            extent,
            clear_color,
            samples,
            ..
        } = *self.common.config();
        let clear_color = frame.view.exposed_clear(clear_color);
        let count = self.common.config().shader_assets.surfaces;
        let world = frame.world;
        let post = frame.post;
        #[cfg(feature = "vfx")]
        let decals = frame.decals;
        #[cfg(feature = "quality-capture")]
        let quality = if self.common.config().shader_assets.quality_capture {
            let [w, h] = extent;
            Some([
                graph.image(
                    crate::quality::TOKEN,
                    sashiko_renderer_core::graph::ImageDesc::rgba8(w, h),
                )?,
                graph.image(
                    crate::quality::SUN,
                    sashiko_renderer_core::graph::ImageDesc::rgba16_float(w, h),
                )?,
            ])
        } else {
            None
        };
        let result = self
            .common
            .add_scene_using(graph, frame, |graph, mut scene| {
                crate::techniques::raster::add_forward_passes(
                    graph,
                    extent,
                    clear_color,
                    samples,
                    scene.has_transparency,
                    scene.visibility.take(),
                    scene.has_overlays(count),
                    scene.primed_depth,
                    scene.prepass.as_ref().map(|batch| {
                        move |pass: &mut sashiko_renderer_core::graph::RasterPass<'_, '_>| {
                            batch.draw(pass)
                        }
                    }),
                    |pass| {
                        if count == 0 {
                            scene.draw_opaque(pass)
                        } else {
                            scene.draw_pbr_opaque(pass)
                        }
                    },
                    |pass| scene.draw_transparent(pass),
                    count,
                    #[cfg(feature = "quality-capture")]
                    quality,
                    post,
                    scene.has_forward_opaque().then_some(
                        |pass: &mut sashiko_renderer_core::graph::RasterPass<'_, '_>| {
                            scene.draw_forward_opaque(pass)
                        },
                    ),
                    world,
                    scene.fog,
                    #[cfg(feature = "vfx")]
                    decals,
                )
            })?;
        #[cfg(feature = "quality-capture")]
        let result = SceneImages { quality, ..result };
        Ok(result)
    }

    /// Tone map and encode the scene's HDR result or a compatible custom HDR
    /// result with this recipe's prepared output settings.
    pub fn add_output(
        &self,
        graph: &mut Graph,
        hdr: ImageHandle,
        exposure: f32,
    ) -> Result<OutputImages, GraphError> {
        self.common.add_output(graph, hdr, exposure)
    }
}
