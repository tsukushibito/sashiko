//! Scene resolution, compatible history, and the preparation of scale alternatives.
use super::*;
use crate::RenderScale;

impl FramePrograms {
    pub(super) fn render_extent(&self, display: [u32; 2], exact: Option<[u32; 2]>) -> [u32; 2] {
        exact.unwrap_or_else(|| self.render_scale.extent(display))
    }

    pub(super) fn resolved_extent(&self, render: [u32; 2], display: [u32; 2]) -> [u32; 2] {
        self.temporal
            .as_ref()
            .map_or(render, |t| t.resolved_extent(render, display))
    }

    pub(super) fn reserve_variant(
        &self,
        frames: NonZeroUsize,
        render: [u32; 2],
        display: [u32; 2],
        config: &StandardConfig,
    ) -> PipelineResult<Preparation> {
        let mut variant = Preparation::new(frames);
        let prep = &mut variant;
        let resolved = self.resolved_extent(render, display);
        #[cfg(feature = "quality-capture")]
        if config.shader_assets.quality_capture {
            if config.shader_assets.surfaces != 2 || self.world.is_some() {
                return Err(
                    "quality capture requires Forward+ AO and standard scene objects".into(),
                );
            }
            let [w, h] = render;
            prep.reserve_transient_image(crate::quality::TOKEN, ImageDesc::rgba8(w, h))?;
            prep.reserve_transient_image(crate::quality::SUN, ImageDesc::rgba16_float(w, h))?;
            prep.add_graph_requirements(sashiko_renderer_core::capacity::GraphRequirements {
                attachments: 2,
                accesses: 2,
                ..Default::default()
            })?;
        }
        #[cfg(feature = "vfx")]
        if let Some(progs) = &self.vfx {
            progs.reserve_for_view(prep, config.samples, self.froxel.is_some())?;
            if self.temporal.as_ref().is_some_and(|p| p.outputs_history()) {
                prep.reserve_copy(VFX_BACKGROUND)?;
                if resolved != render {
                    prep.reserve_transient_image(
                        VFX_BACKGROUND,
                        ImageDesc::rgba16_float(resolved[0], resolved[1]),
                    )?;
                }
            }
        }
        if let Some(m) = &self.meadow {
            m.reserve(prep)?;
        }
        if let Some(w) = &self.world {
            w.reserve(prep, render, config.samples)?;
        }
        if let Some(post) = &self.post {
            if config.display.is_none() {
                return Err("camera post requires a display curve".into());
            }
            if post.motion_required() && self.temporal.is_none() {
                return Err("motion blur requires temporal motion".into());
            }
            post.reserve(
                prep,
                crate::passes::post::PostProcessExtents {
                    raster: render,
                    resolved,
                    // Styled surfaces sample the finished native camera. UI
                    // layout, scaling and text are applied after its optics.
                    output: if self.canvas.surface.is_some() {
                        render
                    } else {
                        display
                    },
                },
            )?;
        }
        if let Some(water) = &self.water {
            if self.froxel.is_none()
                || (config.shadows.is_some() && config.virtual_shadows.is_none())
            {
                return Err(
                    "water requires a froxel sky and either virtual or disabled shadows".into(),
                );
            }
            #[cfg(feature = "quality-capture")]
            let quality = config.shader_assets.quality_capture;
            #[cfg(not(feature = "quality-capture"))]
            let quality = false;
            water.reserve(prep, render, quality)?;
            if let Some(shadows) = &config.virtual_shadows {
                shadows.reserve_extra_receivers(prep)?;
            }
        }
        if let Some(fog) = &self.froxel {
            if config.samples != SampleCount::X1 {
                return Err("froxel fog requires single-sample depth".into());
            }
            fog.reserve(prep, render, display, config.virtual_shadows.is_some())?;
        }
        if let Some(progs) = &self.temporal {
            if config.samples != SampleCount::X1 {
                return Err("temporal reconstruction requires single-sample depth".into());
            }
            if self.needs_motion_pass() {
                progs.reserve(prep, render, resolved)?;
            }
        }
        if self.film.is_some() {
            let shares_canvas = render == display && self.canvas.surface.is_none();
            if config.display.is_some() || self.temporal.is_some() || shares_canvas {
                prep.reserve_transient_image(
                    output::exposure::FILM,
                    ImageDesc::rgba16_float(render[0], render[1]),
                )?;
            }
            prep.reserve_copy(TONE_MAP)?;
        }
        if let Some(surface) = &self.canvas.surface {
            // This texture and its pick/depth grid always have the same size.
            // Display-size history cannot represent that native camera grid.
            if resolved != render {
                return Err("native surface capture requires raster-size reconstruction".into());
            }
            let [w, h] = render;
            prep.reserve_transient_image(SCENE_LINEAR, ImageDesc::rgba16_float(w, h))?;
            prep.reserve_raster_pass(SURFACE_TRANSFER, SampleCount::X1, |pass| {
                pass.transient_attachment(SURFACE_VIEW, ImageDesc::rgba8(w, h))?;
                pass.draws(&surface.scene.pipeline().program, 1)
            })?;
        } else if resolved != display || (self.film.is_some() && render != display) {
            let image = self
                .canvas
                .image
                .as_ref()
                .ok_or("scene scaling requires a Canvas image shader")?;
            let [sw, sh] = render;
            prep.reserve_transient_image(SCENE_LINEAR, ImageDesc::rgba16_float(sw, sh))?;
            prep.reserve_raster_pass("canvas", SampleCount::X1, |pass| {
                pass.attachment()?;
                pass.draws(image, 1)
            })?;
        }
        Ok(variant)
    }

    /// Only built at a change boundary. The active extent is always first.
    pub(super) fn render_sizes(
        &self,
        display: [u32; 2],
        scene_extent: Option<[u32; 2]>,
    ) -> Vec<[u32; 2]> {
        let mut extents = vec![self.render_extent(display, scene_extent)];
        if scene_extent.is_none() {
            for &option in &self.scale_options {
                let size = option.extent(display);
                if !extents.contains(&size) {
                    extents.push(size);
                }
            }
        }
        extents
    }
}

enum ViewChange<'a> {
    Reconfigure(&'a CameraView),
    SceneExtent(Option<[u32; 2]>),
}

impl Renderer {
    /// Reconfigure an existing camera at a resolution or scene change boundary.
    /// Return outstanding captures first. Registered geometry stays on the device.
    pub fn reconfigure(
        &mut self,
        camera: CameraView,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<()> {
        self.configure_view(ViewChange::Reconfigure(&camera), assets, None)
    }

    /// Current raster size, including any scene override.
    pub fn render_extent(&self) -> [u32; 2] {
        self.programs
            .render_extent(self.camera.extent, self.scene_extent)
    }

    /// Select a scale prepared by [SceneAssets::with_render_scale_options].
    /// No device wait or resource creation. Temporal history stays on the
    /// display grid. An explicit scene extent must first be cleared.
    pub fn set_render_scale(&mut self, scale: RenderScale) -> PipelineResult<()> {
        if self.scene_extent.is_some() {
            return Err("an exact extent overrides render scale".into());
        }
        if self.programs.render_scale == scale {
            return Ok(());
        }
        let choice = self
            .programs
            .scale_options
            .iter_mut()
            .find(|s| **s == scale)
            .ok_or("render scale was not prepared")?;
        let extent = scale.extent(self.camera.extent);
        self.drawing
            .parts_mut()
            .0
            .select_frame_extent(self.camera.id, extent)?;
        std::mem::swap(&mut self.programs.render_scale, choice);
        Ok(())
    }

    /// Set the 3D render resolution at a change boundary. Overlays and captures
    /// of composed color use the full output size. Scene depth follows the 3D
    /// render resolution. Pass `None` to follow the configured percentage again.
    /// A render-only change preserves compatible output-resolution history.
    pub fn set_scene_extent(
        &mut self,
        extent: Option<[u32; 2]>,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<()> {
        self.configure_view(ViewChange::SceneExtent(extent), assets, None)
    }

    #[cfg(all(
        windows,
        feature = "presentation",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    pub(super) fn replace_scene_passes(
        &mut self,
        assets: SceneAssets<'_>,
        configure: impl FnOnce(&mut Preparation) -> Result<(), GraphError>,
    ) -> PipelineResult<()> {
        let mut passes = Preparation::new(self.host.frames_in_flight());
        configure(&mut passes)?;
        // This idle reconfiguration replaces prepare_scene. Reclaim the
        // retired uploads here too, including any from an abandoned edit.
        assets.meshes.collect_gpu(self.drawing.runtime())?;
        assets.materials.collect_gpu(self.drawing.runtime())?;
        let camera = self.camera;
        self.configure_view(ViewChange::Reconfigure(&camera), assets, Some(passes))
    }

    fn configure_view(
        &mut self,
        change: ViewChange<'_>,
        assets: SceneAssets<'_>,
        replacement: Option<Preparation>,
    ) -> PipelineResult<()> {
        let (camera, scene_extent) = match change {
            ViewChange::Reconfigure(camera) => (*camera, self.scene_extent),
            ViewChange::SceneExtent(extent) => (self.camera, extent),
        };
        let mut config = self.config.clone();
        let mut plan = Self::prepare(
            camera,
            &mut config,
            scene_extent,
            assets,
            self.destination.clone(),
            self.host.frames_in_flight(),
            &mut self.programs,
        )?;
        include_passes(
            plan.preparation_mut(),
            &self.host,
            self.scene_passes.as_ref(),
            replacement.as_ref(),
        )?;
        let working_set = Self::base_working_set(&plan)?;
        let replaced = self.drawing.replace_fitted_working_set(plan);
        if replaced.is_ok()
            || replaced
                .as_ref()
                .is_err_and(|error| error.is::<crate::pipeline::RetiredViewError>())
        {
            self.config = config;
            if replacement.is_some() {
                self.scene_passes = replacement;
            }
            if camera.id != self.camera.id
                && let Some(eye) = &mut self.eye
            {
                eye.cut = true;
            }
            let old = self.render_extent();
            let new = self.programs.render_extent(camera.extent, scene_extent);
            if let Some(h) = self.history.as_mut() {
                match change {
                    ViewChange::Reconfigure(_) => {
                        h.close(self.drawing.runtime())?;
                        if let Some(fog) = &mut h.fog {
                            fog.resize(camera.extent)?;
                        }
                    }
                    ViewChange::SceneExtent(_) => {
                        if self.programs.resolved_extent(old, camera.extent)
                            != self.programs.resolved_extent(new, camera.extent)
                        {
                            h.discard_temporal(self.drawing.runtime())?;
                        }
                    }
                }
            }
            self.meadow.cut();
            if let Some(w) = self.world.as_mut() {
                w.cut();
            }
            self.camera = camera;
            self.scene_extent = scene_extent;
            self.working_set = working_set;
        }
        replaced
    }
}

// Resize reuses the active set. A scene change supplies the whole successor,
// even when the new scene has no extra passes. The driver protects overlap.
fn include_passes(
    plan: &mut Preparation,
    host: &Preparation,
    current: Option<&Preparation>,
    replacement: Option<&Preparation>,
) -> Result<(), GraphError> {
    for extra in std::iter::once(host).chain(replacement.or(current)) {
        plan.add_requirements(extra.graph_requirements(), extra.working_set())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successive_scene_changes_keep_host_but_do_not_accumulate_passes() {
        use sashiko_renderer_core::capacity::GraphRequirements;
        let set = |passes| {
            let mut prep = Preparation::new(NonZeroUsize::MIN);
            prep.add_graph_requirements(GraphRequirements {
                passes,
                ..Default::default()
            })
            .unwrap();
            prep
        };
        let host = set(3);
        let mut active = set(1);
        for count in [7, 7, 2, 5, 0] {
            let replacement = set(count);
            let mut next = set(10);
            include_passes(&mut next, &host, Some(&active), Some(&replacement)).unwrap();
            assert_eq!(next.graph_requirements().passes, 13 + count);
            active = replacement;
            let mut resized = set(20);
            include_passes(&mut resized, &host, Some(&active), None).unwrap();
            assert_eq!(resized.graph_requirements().passes, 23 + count);
        }
    }

    #[test]
    fn alternatives_share_rounded_extents_and_yield_to_exact_override() {
        let p = FramePrograms {
            render_scale: RenderScale::percent(50).unwrap(),
            scale_options: vec![RenderScale::percent(51).unwrap(), RenderScale::default()],
            ..Default::default()
        };
        assert_eq!(p.render_sizes([9, 5], None), [[5, 3], [9, 5]]);
        assert_eq!(p.render_sizes([9, 5], Some([13, 7])), [[13, 7]]);
    }
}
