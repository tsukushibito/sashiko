//! Scene resolution, compatible history, and the preparation of scale alternatives.
use super::*;

/// Per-axis percentage of the display size used to render the 3D scene.
/// A scene extent override takes precedence. HUD and display readback
/// always retain the requested output resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderScale(u8);

impl Default for RenderScale {
    fn default() -> Self {
        Self(100)
    }
}

impl RenderScale {
    pub fn percent(percent: u8) -> Result<Self, GraphError> {
        if !(50..=100).contains(&percent) {
            return Err(GraphError::invalid_input(
                "render scale must be 50..=100 percent",
            ));
        }
        Ok(Self(percent))
    }

    pub fn as_percent(self) -> u8 {
        self.0
    }

    pub fn extent(self, display: [u32; 2]) -> [u32; 2] {
        display.map(|x| ((u64::from(x) * u64::from(self.0) + 50) / 100) as u32)
    }
}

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
                    output: display,
                },
            )?;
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
        if self.film.is_some() && (config.display.is_some() || self.temporal.is_some()) {
            prep.reserve_transient_image(
                output::exposure::FILM,
                ImageDesc::rgba16_float(render[0], render[1]),
            )?;
            if config.display.is_none() {
                prep.reserve_copy(TONE_MAP)?;
            }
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
        self.configure_view(ViewChange::Reconfigure(&camera), assets)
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
        self.configure_view(ViewChange::SceneExtent(extent), assets)
    }

    fn configure_view(
        &mut self,
        change: ViewChange<'_>,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<()> {
        let (camera, scene_extent) = match change {
            ViewChange::Reconfigure(camera) => (*camera, self.scene_extent),
            ViewChange::SceneExtent(extent) => (self.camera, extent),
        };
        if scene_extent.is_some_and(|extent| extent.contains(&0)) {
            return Err("3D render extent must be nonzero".into());
        }
        let mut plan = Self::prepare(
            camera,
            self.config.clone(),
            scene_extent,
            assets,
            self.destination.clone(),
            self.host.frames_in_flight(),
            &self.programs,
        )?;
        plan.preparation_mut()
            .add_requirements(self.host.graph_requirements(), self.host.working_set())?;
        let working_set = Self::base_working_set(&plan)?;
        let replaced = self.drawing.replace_fitted_working_set(plan);
        if replaced.is_ok()
            || replaced
                .as_ref()
                .is_err_and(|error| error.is::<crate::pipeline::RetiredViewError>())
        {
            if camera.id != self.camera.id
                && let Some(eye) = &mut self.eye
            {
                eye.cut = true;
            }
            let old = self.render_extent();
            let new = self.programs.render_extent(camera.extent, scene_extent);
            // Changing between an exact size and a percentage can leave
            // the raster unchanged. It must not reset an otherwise valid view.
            let compatible = matches!(change, ViewChange::SceneExtent(_))
                && self.programs.resolved_extent(old, camera.extent)
                    == self.programs.resolved_extent(new, camera.extent);
            if !compatible && let Some(h) = self.temporal.as_mut() {
                h.close(self.drawing.runtime())?;
                if let Some(fog) = &mut h.fog {
                    fog.resize(camera.extent)?;
                }
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_rounds_each_axis_without_empty_pixels_or_overflow() {
        for invalid in [0, 49, 101, 255] {
            assert!(RenderScale::percent(invalid).is_err());
        }
        let half = RenderScale::percent(50).unwrap();
        assert_eq!(half.extent([1, 23]), [1, 12]);
        assert_eq!(half.extent([u32::MAX, 2]), [1 << 31, 1]);
        assert_eq!(RenderScale::percent(67).unwrap().extent([41, 23]), [27, 15]);
        assert_eq!(RenderScale::default().extent([u32::MAX, 1]), [u32::MAX, 1]);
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
