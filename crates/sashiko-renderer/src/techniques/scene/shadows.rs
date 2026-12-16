//! Record the cascades and rectangle faces selected by the current view.
use super::*;
use crate::passes::pbr::add_shadow_pass;

impl PreparedScene {
    pub(super) fn add_rect_shadows(
        &mut self,
        graph: &mut Graph,
        frame: &PbrDrawInput<'_>,
        transforms: Option<InstanceBuffer>,
    ) -> Result<Option<ImageView>, GraphError> {
        use crate::pbr::rect_shadows::{FACES, atlas_desc, matrix, tile};
        use sashiko_renderer_core::graph::{Attachment, LoadOp, RasterAttachments, StoreOp};
        if frame.lights.shadowed_rect_count() == 0 {
            return Ok(None);
        }
        let desc = atlas_desc(self.limits.max_shadowed_rect_lights)?;
        let (image, reuse) = match frame.rect_target {
            Some(target) => {
                graph.require_image_desc(target.image, desc)?;
                (target.image, target.reused())
            }
            None => (graph.image("rectangle shadows", desc)?, false),
        };
        let atlas = graph.image_view(image, 0, 0)?;
        if reuse {
            return Ok(Some(atlas));
        }
        let program = &self.programs.world.shadow;
        let model = self.programs.model.as_ref().map(|p| &p.shadow);
        let initialize = frame.rect_target.is_none_or(|t| t.initialize);
        let mut clear_atlas = initialize;
        for (ordinal, light) in frame.lights.shadow_emitters().enumerate() {
            let slot = frame.rect_target.map_or(ordinal, |t| t.slot(ordinal));
            for face in 0..FACES {
                if frame.rect_target.is_some_and(|t| !t.dirty(ordinal, face)) {
                    continue;
                }
                let index = slot * FACES + face;
                if !initialize {
                    graph.clear_depth_rect("reset rectangle face", atlas, tile(desc, index))?;
                }
                let projection = matrix(light, face);
                let mut bytes = [0; VIEW_BYTES];
                for (to, v) in bytes[128..192]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(projection.as_flattened())
                {
                    to.copy_from_slice(&v.to_le_bytes());
                }
                let camera = graph.buffer("rectangle projection", camera_desc())?;
                graph.upload_buffer("rectangle projection upload", camera, 0, &bytes)?;
                self.shadow.reset_bindings(frame.materials.len());
                self.shadow.record(
                    graph,
                    program,
                    Bindings::Shadow { camera, cascade: 0 },
                    frame.materials,
                    frame.casters.iter().copied(),
                    model.zip(transforms),
                )?;
                graph.raster(
                    "rectangle shadow face",
                    RasterAttachments {
                        colors: &[],
                        color_resolves: &[],
                        depth: Some(Attachment {
                            view: atlas,
                            load: if std::mem::take(&mut clear_atlas) {
                                LoadOp::Clear(1.)
                            } else {
                                LoadOp::Load
                            },
                            store: StoreOp::Store,
                        }),
                    },
                    |pass| {
                        let viewport = Some(tile(desc, index));
                        pass.set_viewport(viewport)?;
                        pass.set_scissor(viewport)?;
                        self.shadow.draw(pass, program, model)?;
                        if let Some(draws) = frame.forward_draws {
                            draws.draw_rect_shadow(pass, ordinal * FACES + face)?;
                        }
                        Ok(())
                    },
                )?;
            }
        }
        Ok(Some(atlas))
    }

    pub(super) fn add_shadows(
        &mut self,
        graph: &mut Graph,
        camera: BufferHandle,
        frame: &PbrDrawInput<'_>,
        settings: ShadowSettings,
        sources: [ShadowSource<'_>; CASCADE_COUNT],
        transforms: Option<InstanceBuffer>,
    ) -> Result<[ImageView; CASCADE_COUNT], GraphError> {
        let desc = shadow_desc(settings);
        let program = &self.programs.world.shadow;
        let instanced = self.programs.model.as_ref().map(|model| &model.shadow);
        let materials = frame.materials;
        self.shadow.reset_bindings(materials.len());
        let mut views = [None; CASCADE_COUNT];
        for (cascade, source) in sources.into_iter().enumerate() {
            let image = match source {
                ShadowSource::Reuse(image)
                | ShadowSource::Render {
                    target: Some(image),
                    ..
                } => image,
                ShadowSource::Render { target: None, .. } => {
                    graph.image(SHADOW_IMAGES[cascade], desc)?
                }
            };
            let view = graph.image_view(image, 0, 0)?;
            if let ShadowSource::Render { casters, .. } = source {
                self.shadow.record(
                    graph,
                    program,
                    Bindings::Shadow { camera, cascade },
                    materials,
                    casters.iter().copied(),
                    instanced.zip(transforms),
                )?;
                add_shadow_pass(graph, cascade, view, |pass| {
                    self.shadow.draw(pass, program, instanced)?;
                    if let Some(draws) = frame.forward_draws {
                        draws.draw_shadow(pass, cascade)?;
                    }
                    Ok(())
                })?;
            }
            views[cascade] = Some(view);
        }
        Ok(views.map(Option::unwrap))
    }
}
