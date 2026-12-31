//! Scene composition. Opaque history precedes lens effects and particles.
//! The final display transform and overlays use the stable output grid.
use super::*;
use crate::{passes::post::PostProcessFrame, pbr::Sun, view::ViewImages};

type Film<'a> = (output::FilmOutput<'a>, &'a output::FilmProgram);

#[derive(Clone, Copy)]
struct Projection {
    camera: CameraView,
    resolved: [u32; 2],
    #[cfg(feature = "vfx")]
    stable: crate::pbr::ViewInput,
}

struct DisplayInput<'a> {
    hdr: ImageHandle,
    metered: Option<ImageHandle>,
    resolved: [u32; 2],
    scale: f32,
    gain: f32,
    film: Option<Film<'a>>,
    physical: bool,
}

impl<'a> Frame<'a> {
    pub(super) fn draw_with_output(
        &mut self,
        input: SceneInput<'_>,
        scale: f32,
        mut film: Option<Film<'_>>,
        #[cfg(feature = "vfx")] effects: Option<(
            &mut crate::vfx::VfxLayer,
            crate::core::graph::ImageView,
        )>,
    ) -> Result<(), GraphError> {
        if self.linear.is_some() || self.surface_view.is_some() {
            return Err(GraphError::invalid_input(
                "draw the main scene before its overlays",
            ));
        }
        #[cfg(feature = "vfx")]
        let effects = effects.and_then(|(layer, atlas)| {
            layer.reset_recording();
            (layer.world.stats().particles > 0 || layer.rain.len() > 0).then_some((layer, atlas))
        });
        #[cfg(feature = "vfx")]
        let world_vfx = effects.is_some();
        #[cfg(not(feature = "vfx"))]
        let world_vfx = false;
        let projection = self.project_scene(scale, input.sun, world_vfx)?;
        let mut input = input;
        if let (Some(h), Some(programs)) = (self.history.as_mut(), self.programs.froxel.as_ref()) {
            input.fog = Some(h.start_fog(
                programs,
                self.recording.graph(),
                self.film_capture,
                projection.camera.camera,
                input.sun,
                !input.lights.as_slice().is_empty(),
            )?);
        }
        let Projection {
            camera, resolved, ..
        } = projection;
        #[cfg(feature = "vfx")]
        let vfx = self.prepare_effects(projection, effects, input.sun, input.fog)?;
        #[cfg(feature = "vfx")]
        let input = {
            let mut input = input;
            input.decals = vfx.and_then(|d| d.decals());
            input
        };
        let post = self.begin_post(camera, input.sun)?;
        let physical = film.is_some();
        let (images, hdr, velocity) = self.reconstruct(input, camera, post, &mut film)?;
        self.scene_scale = Some(scale);
        let metered = if post.is_some()
            && let Some(eye) = self.eye.as_deref()
            && eye.settings.mode == output::ExposureMode::Auto
        {
            Some(eye.meter(self.recording.graph(), hdr)?)
        } else {
            None
        };
        #[cfg(feature = "vfx")]
        let before_optics = hdr;
        let hdr = if let Some(p) = post {
            p.optics(self.recording.graph(), hdr, images.depth, velocity)?
        } else {
            hdr
        };
        #[cfg(feature = "vfx")]
        let hdr = self.compose_effects(vfx, images, hdr, before_optics, resolved)?;
        if self.film_capture {
            self.raw_film = Some(hdr);
        }
        let hdr = if let Some(p) = &post {
            p.hdr(self.recording.graph(), hdr)?
        } else {
            hdr
        };
        self.map_to_display(DisplayInput {
            hdr,
            metered,
            resolved,
            scale,
            gain: camera.camera.pre_exposure,
            film,
            physical,
        })?;
        if let Some(p) = post {
            self.linear = Some(p.display(self.recording.graph(), self.linear.unwrap())?);
        }
        if let Some(surface) = self.programs.canvas.surface() {
            // Resolve the camera's display passes before transferring it into
            // the UI. The final linear target belongs to compose_surface.
            let [w, h] = self.camera.extent;
            let graph = self.recording.graph();
            let source = graph.image_view(self.linear.take().expect("mapped scene"), 0, 0)?;
            let dst = graph.image(SURFACE_VIEW, ImageDesc::rgba8(w, h))?;
            surface
                .scene()
                .write(graph, SURFACE_TRANSFER, source, dst)?;
            self.surface_view = Some(dst);
        }
        Ok(())
    }

    fn project_scene(
        &mut self,
        scale: f32,
        sun: Sun,
        world_vfx: bool,
    ) -> Result<Projection, GraphError> {
        let mut camera = self.camera;
        let resolved = if self.film_capture {
            camera.extent
        } else {
            self.programs
                .resolved_extent(camera.extent, self.output_extent)
        };
        let gain = if self.film_capture || !self.standard_radiance {
            1.
        } else if let Some(eye) = &self.eye {
            eye.pre_exposure(scale, sun, self.post.and_then(|p| p.exposure_estimate()))
        } else {
            scale.clamp(2.0_f32.powi(-24), 2.0_f32.powi(24))
        };
        camera.camera.pre_exposure = gain;
        let reconstruct =
            (!self.film_capture && self.history.is_some()) || self.programs.froxel.is_some();
        if reconstruct {
            camera.camera = camera.camera.unit_clip_depth()?;
        }
        #[cfg(feature = "vfx")]
        let stable = camera.camera;
        if !self.film_capture
            && let (Some(h), Some(progs)) = (self.history.as_mut(), &self.programs.temporal)
        {
            camera.camera = h.project(camera.camera, camera.extent, resolved, progs)?;
        }
        // All depth consumers use this final, possibly jittered projection.
        if reconstruct
            || world_vfx
            || self
                .programs
                .post
                .as_ref()
                .zip(self.post)
                .is_some_and(|(p, profile)| p.needs_inverse(profile))
        {
            camera.camera = camera.camera.with_inverse()?;
        }
        Ok(Projection {
            camera,
            resolved,
            #[cfg(feature = "vfx")]
            stable,
        })
    }

    fn begin_post(
        &mut self,
        camera: CameraView,
        sun: Sun,
    ) -> Result<Option<PostProcessFrame<'a>>, GraphError> {
        self.programs
            .post
            .as_ref()
            .zip(self.post)
            .map(|(p, settings)| {
                let g = self.recording.graph();
                let motion = self
                    .history
                    .as_deref()
                    .map(|h| h.motion_context())
                    .unwrap_or_else(|| crate::passes::post::CameraMotion {
                        frame_index: g.graph_id(),
                        ..Default::default()
                    });
                p.begin(g, settings, camera.camera, sun, motion)
            })
            .transpose()
    }

    fn reconstruct(
        &mut self,
        input: SceneInput<'_>,
        camera: CameraView,
        post: Option<PostProcessFrame<'_>>,
        film: &mut Option<Film<'_>>,
    ) -> Result<(ViewImages, ImageHandle, Option<ImageHandle>), GraphError> {
        let gain = camera.camera.pre_exposure;
        let mut input = input;
        input.post = post;
        if let Some(layer) = &mut input.meadow {
            layer.motion &=
                !self.film_capture && self.history.as_ref().is_some_and(|h| h.temporal.is_some());
        }
        if let Some(surface) = input.surface {
            let programs = self
                .programs
                .water
                .as_ref()
                .ok_or_else(|| GraphError::invalid_input("water programs not prepared"))?;
            let sky = input
                .fog
                .ok_or_else(|| GraphError::invalid_input("water requires atmospheric lighting"))?;
            input.water = Some(programs.record(
                self.recording.graph(),
                input.meshes,
                surface,
                camera,
                sky,
            )?);
        }
        if let (Some(w), Some(p)) = (self.world.as_deref_mut(), self.programs.world.as_ref()) {
            input.world = w.prepare_draw(
                self.recording.graph(),
                p,
                camera.camera,
                input.sun,
                camera.extent,
                self.history.as_deref().map_or(0., |h| h.coverage_phase()),
            )?;
        }
        let images = self.recording.draw_scene(&camera, input)?;
        #[cfg(feature = "window-capture")]
        {
            self.depth = images.depth;
        }

        // The film pass consumes coverage in alpha. Motion and temporal
        // reconstruction subsequently reuse alpha for exposure and depth.

        if !self.film_capture
            && let Some(h) = self.history.as_mut()
            && h.temporal.is_none()
        {
            h.record_view(camera.camera);
            return Ok((images, images.color, None));
        }
        let (hdr, velocity) = if !self.film_capture
            && let (Some(h), Some(progs)) = (self.history.as_mut(), &self.programs.temporal)
        {
            let breeze = self
                .recording
                .update::<crate::pipeline::StandardPipeline>(camera.id)
                .and_then(|u| u.scene.meadow_motion);
            let (hdr, mv) = self
                .recording
                .with_view_geometry::<crate::pipeline::StandardPipeline, _>(
                    camera.id,
                    input,
                    |g, scene, pipeline| {
                        let source = if let Some((mut film, program)) = film.take() {
                            film.light_scale *= gain;
                            film.shift_rays(h.motion_context().raster_shift);
                            let image =
                                g.image(output::exposure::FILM, g.image_desc(images.color)?)?;
                            let view = g.image_view(images.color, 0, 0)?;
                            output::film_composite(g, TONE_MAP, view, image, film, program)?;
                            image
                        } else {
                            images.color
                        };
                        h.record(
                            progs,
                            g,
                            camera.camera,
                            input.sun,
                            images.depth.ok_or_else(|| {
                                GraphError::invalid_input("missing temporal depth")
                            })?,
                            (
                                source,
                                Some(crate::passes::temporal::MotionSources {
                                    geometry: scene,
                                    breeze,
                                    pipeline,
                                    world: input.world,
                                    water: input.water.zip(input.surface),
                                }),
                            ),
                        )
                    },
                )?;
            (hdr, Some(mv))
        } else {
            (images.color, None)
        };
        #[cfg(feature = "quality-capture")]
        {
            self.velocity = velocity;
        }
        Ok((images, hdr, velocity))
    }

    #[cfg(feature = "vfx")]
    fn prepare_effects<'f>(
        &mut self,
        projection: Projection,
        effects: Option<(&'f mut crate::vfx::VfxLayer, crate::core::graph::ImageView)>,
        sun: Sun,
        fog: Option<crate::passes::froxel::FogFrame<'_>>,
    ) -> Result<Option<crate::vfx::DrawList<'f>>, GraphError>
    where
        'a: 'f,
    {
        let Projection {
            camera,
            resolved,
            stable,
        } = projection;
        let vfx = if let Some((layer, atlas)) = effects {
            if self.film_capture {
                return Err(GraphError::invalid_input(
                    "world VFX requires a display frame",
                ));
            }
            let p = self
                .programs
                .vfx
                .as_ref()
                .ok_or_else(|| GraphError::invalid_input("VFX not prepared"))?;
            let air = self
                .history
                .as_ref()
                .and_then(|h| h.atmosphere)
                .filter(|_| fog.is_none());
            let list = layer.world(
                self.recording.graph(),
                p,
                atlas,
                (
                    &CameraView {
                        extent: resolved,
                        camera: stable,
                        ..self.camera
                    },
                    camera.camera,
                    self.history
                        .as_ref()
                        .and_then(|h| h.motion_context().previous),
                    self.delta.unwrap_or(1. / 60.),
                ),
                sun,
                air,
            )?;
            Some(if let Some(fog) = fog {
                list.with_fog(self.recording.graph(), p, fog)?
            } else {
                list
            })
        } else {
            None
        };
        Ok(vfx)
    }

    #[cfg(feature = "vfx")]
    fn compose_effects(
        &mut self,
        vfx: Option<crate::vfx::DrawList<'_>>,
        images: ViewImages,
        hdr: ImageHandle,
        before_optics: ImageHandle,
        resolved: [u32; 2],
    ) -> Result<ImageHandle, GraphError> {
        let hdr = if let Some(draw) = vfx.filter(|d| d.sprites()) {
            let g = self.recording.graph();
            let depth = images
                .depth
                .ok_or_else(|| GraphError::invalid_input("VFX requires depth"))?;
            // Keep particles out of exported history. Optics, atmosphere
            // and supersampled history reduction already own private targets.
            let composite = if hdr == before_optics
                && self
                    .programs
                    .temporal
                    .as_ref()
                    .is_some_and(|p| p.outputs_history())
            {
                let target = if resolved == self.camera.extent {
                    images.color
                } else {
                    g.image(
                        VFX_BACKGROUND,
                        ImageDesc::rgba16_float(resolved[0], resolved[1]),
                    )?
                };
                g.copy_image(VFX_BACKGROUND, hdr, target)?;
                target
            } else {
                hdr
            };
            draw.compose(g, composite, depth)?;
            composite
        } else {
            hdr
        };
        Ok(hdr)
    }

    fn map_to_display(&mut self, input: DisplayInput<'_>) -> Result<(), GraphError> {
        let DisplayInput {
            hdr,
            metered,
            resolved,
            scale,
            gain,
            film,
            physical,
        } = input;
        let view = self.graph().image_view(hdr, 0, 0)?;
        let scaled = resolved != self.output_extent;
        let target = if scaled || self.programs.canvas.surface().is_some() {
            let [w, h] = self.camera.extent;
            self.graph()
                .image(SCENE_LINEAR, ImageDesc::rgba16_float(w, h))?
        } else {
            self.new_target()?
        };
        if let Some(eye) = self.eye.as_deref() {
            let g = self.recording.graph();
            let source = if let Some((mut film, program)) = film {
                film.light_scale *= gain;
                let [w, h] = resolved;
                let image = g.image(output::exposure::FILM, ImageDesc::rgba16_float(w, h))?;
                output::film_composite(g, TONE_MAP, view, image, film, program)?;
                image
            } else {
                hdr
            };
            self.update = eye.draw(
                g,
                source,
                target,
                scale,
                gain,
                self.delta,
                metered,
                self.post
                    .map_or([-24., 4., 3., 1.], |p| p.settings().adaptation),
            )?;
        } else if let Some((film, program)) = film {
            output::film_composite(self.graph(), TONE_MAP, view, target, film, program)?;
            if self.film_capture {
                self.raw_film = Some(target);
            }
        } else if physical || self.film_capture {
            // Linear camera output without display mapping. Give overlays
            // a separate image even if the result is exported as history.
            self.graph().copy_image(TONE_MAP, hdr, target)?;
        } else {
            self.programs.output()?.tone_map(
                self.recording.graph(),
                TONE_MAP,
                view,
                target,
                scale / gain,
            )?;
        }
        if scaled && self.programs.canvas.surface().is_none() {
            let image = self.graph().image_view(target, 0, 0)?;
            let [w, h] = self.output_extent;
            self.draw_overlay(&[Layer {
                rect: crate::core::graph::RasterRect::new(0, 0, w, h),
                clip: None,
                paint: canvas::Paint::Image(image),
            }])?;
        } else {
            self.linear = Some(target);
        }
        Ok(())
    }
}
