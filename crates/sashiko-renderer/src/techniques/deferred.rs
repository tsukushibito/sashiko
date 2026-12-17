//! Single-sample Deferred PBR with a typed G-buffer and Forward transparency.

use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{
        Attachment, Graph, GraphError, ImageDesc, ImageHandle, LoadOp, RasterAttachments,
        SampleCount, StoreOp,
    },
};

use crate::{
    passes::{
        output::OutputImages,
        pbr::{
            ForwardPrograms, TransformTechnique, blend_program,
            deferred::{self, DeferredPrograms, GBuffer},
            shadow_program,
        },
    },
    pbr::{Bounds, Environment, PreparedView, SceneLimits, Sun, ViewInput},
    techniques::{
        FrameImages, PbrDrawInput, SceneImages,
        scene::{DrawMode, PreparedScene},
    },
};

use super::PbrConfig;

/// Prepared Deferred programs, frame capacities and PBR scratch.
pub struct Prepared {
    pub(super) common: PreparedScene,
    shaders: DeferredPrograms,
}

/// Prepare a 1× Deferred scene with three RGBA16F material planes, RGBA8 diffuse parameters and D32
/// depth. Opaque and alpha-mask draws contribute material data. Transparent
/// draws retain caller order in a later Forward pass.
pub fn prepare(
    config: PbrConfig,
    limits: SceneLimits,
    shaders: DeferredPrograms,
) -> Result<Prepared, GraphError> {
    if limits.max_local_lights > 0 && shaders.local_lighting().is_none() {
        return Err(GraphError::invalid_input(
            "deferred local lights were not prepared",
        ));
    }
    if config.samples != SampleCount::X1 {
        return Err(GraphError::invalid_input(
            "Deferred PBR requires single-sample targets",
        ));
    }
    let shaders = shaders.with_surfaces(&config.shader_assets)?;
    let programs = ForwardPrograms {
        opaque: shaders.geometry().clone(),
        blend: blend_program(),
        shadow: shadow_program(),
    };
    let extent = config.extent;
    let mut common = PreparedScene::new(
        config,
        limits,
        programs,
        false,
        DrawMode::Indirect,
        Some(TransformTechnique::Deferred),
        None,
    )?;
    deferred::reserve_passes(common.preparation_mut(), extent, true, &shaders)?;
    Ok(Prepared { common, shaders })
}

impl Prepared {
    pub fn preparation(&self) -> &Preparation {
        self.common.preparation()
    }

    pub fn prepare_view(
        &self,
        view: ViewInput,
        sun: Sun,
        bounds: Bounds,
        environment: Environment,
    ) -> Result<PreparedView, GraphError> {
        self.common.prepare_view(view, sun, bounds, environment)
    }

    /// Declare the shadows, G-buffer, full-screen lighting and transparent
    /// scene. The depth in the G-buffer is shared with the Forward pass.
    pub fn add_scene(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
    ) -> Result<SceneImages, GraphError> {
        self.add_scene_with_gbuffer(graph, frame, |_, _| Ok(()))
    }

    /// Append a G-buffer consumer after lighting and before Forward composition.
    /// A caller that needs geometry depth later can copy it in this callback.
    pub fn add_scene_with_gbuffer(
        &mut self,
        graph: &mut Graph,
        frame: PbrDrawInput<'_>,
        consume: impl FnOnce(&mut Graph, GBuffer) -> Result<(), GraphError>,
    ) -> Result<SceneImages, GraphError> {
        let config = self.common.config();
        let [width, height] = config.extent;
        let view_projection = *frame.view.matrix();
        let inverse = frame.view.inverse()?;
        let mut gbuffer = None;
        let world = frame.world;
        let post = frame.post;
        let clear = frame.view.exposed_clear(config.clear_color);
        #[cfg(feature = "vfx")]
        let decals = frame.decals;
        let scene = self.common.add_scene_using(graph, frame, |graph, scene| {
            let hdr = graph.image("hdr", ImageDesc::rgba16_float(width, height))?;
            let depth = graph.image("depth", ImageDesc::depth32(width, height))?;
            let hdr_view = graph.image_view(hdr, 0, 0)?;
            let depth_view = graph.image_view(depth, 0, 0)?;
            let (views, hdr) = deferred::append_with_post(
                graph,
                deferred::Inputs {
                    hdr: hdr_view,
                    depth: depth_view,
                    clear,
                    camera: scene.camera,
                    view_projection,
                    lighting: scene.lighting,
                    local_lights: scene.local_lights,
                },
                &self.shaders,
                inverse,
                post,
                |pass, _| scene.draw_pbr_opaque(pass),
                |graph, views, colors| {
                    consume(graph, views)?;
                    if scene.has_materials() {
                        // Preserve the G-buffer for its explicit consumer. The
                        // overlay contributes to all post planes before GTAO/SSR.
                        let mut loaded = [colors[0]; 4];
                        for (dst, src) in loaded.iter_mut().zip(colors) {
                            *dst = Attachment {
                                load: LoadOp::Load,
                                ..*src
                            };
                        }
                        graph.raster(
                            "scene_materials",
                            RasterAttachments {
                                colors: &loaded[..colors.len()],
                                color_resolves: &[],
                                depth: Some(Attachment {
                                    view: depth_view,
                                    load: LoadOp::Load,
                                    store: StoreOp::Store,
                                }),
                            },
                            |pass| scene.draw_materials(pass),
                        )?;
                    }
                    Ok(())
                },
            )?;
            let forward = |graph: &mut Graph,
                           hdr,
                           opaque: bool,
                           transparent: bool|
             -> Result<(), GraphError> {
                if !opaque && !transparent {
                    return Ok(());
                }
                graph.raster(
                    if opaque {
                        "scene_forward"
                    } else {
                        "scene_transparent"
                    },
                    RasterAttachments {
                        color_resolves: &[],
                        colors: &[Attachment {
                            view: graph.image_view(hdr, 0, 0)?,
                            load: LoadOp::Load,
                            store: StoreOp::Store,
                        }],
                        depth: Some(Attachment {
                            view: depth_view,
                            load: LoadOp::Load,
                            store: StoreOp::Store,
                        }),
                    },
                    |pass| {
                        if opaque {
                            scene.draw_forward_opaque(pass)?;
                        }
                        if transparent {
                            scene.draw_transparent(pass)?;
                        }
                        Ok(())
                    },
                )?;
                Ok(())
            };
            let opaque = scene.has_forward_opaque();
            #[cfg(feature = "vfx")]
            let opaque = if let Some(draws) = decals {
                forward(graph, hdr, opaque, false)?;
                draws.project(graph, hdr, depth)?;
                false
            } else {
                opaque
            };
            let hdr = if world.is_some() || scene.fog.is_some() {
                forward(graph, hdr, opaque, false)?;
                if let Some(layer) = world {
                    layer.record(graph, hdr, depth)?;
                }
                let hdr = match scene.fog {
                    Some(fog) => fog.apply(graph, hdr, depth)?,
                    None => hdr,
                };
                forward(graph, hdr, false, scene.has_transparency)?;
                hdr
            } else {
                forward(graph, hdr, opaque, scene.has_transparency)?;
                hdr
            };
            // A later depth writer invalidates the link to the deferred planes.
            gbuffer = (!scene.has_forward_opaque() && !scene.has_materials() && world.is_none())
                .then_some(views);
            Ok((hdr, Some(depth)))
        })?;
        Ok(SceneImages { gbuffer, ..scene })
    }

    pub fn add_output(
        &self,
        graph: &mut Graph,
        hdr: ImageHandle,
        exposure: f32,
    ) -> Result<OutputImages, GraphError> {
        self.common.add_output(graph, hdr, exposure)
    }

    /// Append the scene and SDR output. Missing output or invalid exposure is
    /// rejected before declaring any work. Discard the Graph on later errors.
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
}
