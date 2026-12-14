//! Standard scene and Canvas composition into a single output.
use crate::{
    canvas::{self, FrameCanvas, Layer},
    passes::output::{self, SdrOutput},
    pipeline::{
        CameraGroup, CameraView, GeometryPrograms, PipelineResult, PreparedSetup, RendererSetup,
        SceneAssets, SceneFrame, SceneInput, SceneRenderer, StandardConfig,
    },
};
use sashiko_renderer_core::{
    capacity::Preparation,
    graph::{Graph, GraphError, ImageDesc, ImageHandle, LoadOp, PassHandle, SampleCount},
    runtime::{FrameId, FrameSubmission, Runtime, RuntimeConfig},
};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[cfg(all(
    windows,
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]
mod window;
#[cfg(all(
    windows,
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]
pub use window::{WindowRenderer, WindowRendererConfig};

#[cfg(all(
    windows,
    feature = "presentation",
    feature = "window-capture",
    any(feature = "vulkan", feature = "d3d12")
))]
pub struct WindowCapture<'a> {
    pub tag: u64,
    pub extent: [u32; 2],
    pub plane: CapturePlane,
    pub exposure: Option<DisplayExposure>,
    pub bytes: &'a [u8],
    /// D32 at its native scene extent, from the same submission as the color.
    /// Present only for DisplayAndDepth.
    pub scene_depth: Option<([u32; 2], &'a [u8])>,
}

#[cfg(feature = "window-capture")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePlane {
    DisplayColor,
    SceneDepth,
    DisplayAndDepth,
}

#[cfg(all(
    windows,
    feature = "window-capture",
    feature = "presentation",
    any(feature = "vulkan", feature = "d3d12")
))]
const PAIRED_DEPTH: &str = "frame scene depth";

const EXPOSURE_READBACK: &str = "capture camera exposure";
#[derive(Clone, Copy, Debug)]
pub struct DisplayExposure {
    pub settings: output::CameraDisplay,
    pub locked: bool,
    pub base_ev: f32,
    pub effective_scale: f32,
}
#[derive(Clone, Copy)]
struct ExposureReadback {
    settings: output::CameraDisplay,
    locked: bool,
    scale: f32,
    sequence: u64,
    pixels: Option<PassHandle>,
}
impl ExposureReadback {
    fn resolve(
        self,
        result: &mut sashiko_renderer_core::runtime::FrameCompletion,
    ) -> PipelineResult<DisplayExposure> {
        let base_ev = match (self.settings.mode, self.pixels) {
            (output::ExposureMode::Fixed(ev), _) => ev,
            (output::ExposureMode::Auto, Some(pixels)) => {
                let mut bytes = [0u8; 8];
                result.readback_into(pixels, &mut bytes)?;
                let word = |i| half::f16::from_le_bytes([bytes[i], bytes[i + 1]]).to_f32();
                word(0) + word(2)
            }
            _ => return Err("missing camera exposure history".into()),
        };
        Ok(DisplayExposure {
            settings: self.settings,
            locked: self.locked,
            base_ev,
            effective_scale: self.scale * self.settings.compensation_ev.exp2() * base_ev.exp2(),
        })
    }
}
const LINEAR: &str = "frame linear";
const OUTPUT: &str = "frame output";
const TRANSFER: &str = "frame output transfer";
const READBACK: &str = "frame pixels";
const TONE_MAP: &str = "frame tone map";
const SCENE_LINEAR: &str = "scene display linear";

#[derive(Clone)]
enum FrameDestination {
    Capture(GeometryPrograms),
    #[cfg(all(
        windows,
        feature = "presentation",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    Window(sashiko_renderer_core::PresentationConfig),
    #[cfg(all(
        windows,
        feature = "presentation",
        feature = "window-capture",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    CaptureWindow(sashiko_renderer_core::PresentationConfig, bool),
}

impl FrameDestination {
    fn programs(&self) -> GeometryPrograms {
        match self {
            Self::Capture(programs) => programs.clone(),
            #[cfg(all(
                windows,
                feature = "presentation",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            _ => GeometryPrograms::Forward,
        }
    }

    fn encoding(&self, fxaa: bool) -> SdrOutput {
        match self {
            Self::Capture(_) => SdrOutput::capture(fxaa),
            #[cfg(all(
                windows,
                feature = "presentation",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            Self::Window(_) => SdrOutput::display(fxaa),
            #[cfg(all(
                windows,
                feature = "presentation",
                feature = "window-capture",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            Self::CaptureWindow(..) => SdrOutput::display(fxaa),
        }
    }
}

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

#[cfg(feature = "vfx")]
const VFX_BACKGROUND: &str = "VFX background";

#[derive(Clone, Default)]
pub(crate) struct FramePrograms {
    pub(crate) render_scale: RenderScale,
    pub(crate) scale_options: Vec<RenderScale>,
    #[cfg(feature = "vfx")]
    pub(crate) vfx: Option<crate::vfx::VfxPrograms>,
    pub(crate) post: Option<crate::passes::post::PostProcessPrograms>,
    pub(crate) world: Option<crate::world::WorldPrograms>,
    pub(crate) temporal: Option<crate::passes::temporal::TemporalPrograms>,
    pub(crate) pbr: Option<crate::passes::pbr::PbrShaderAssets>,
    pub(crate) canvas: FrameCanvas,
    pub(crate) film: Option<output::FilmProgram>,
    pub(crate) display: Option<output::DisplayPrograms>,
    pub(crate) output: Option<output::OutputPrograms>,
}

impl FramePrograms {
    fn render_extent(&self, display: [u32; 2], exact: Option<[u32; 2]>) -> [u32; 2] {
        exact.unwrap_or_else(|| self.render_scale.extent(display))
    }

    fn resolved_extent(&self, render: [u32; 2], display: [u32; 2]) -> [u32; 2] {
        self.temporal
            .as_ref()
            .map_or(render, |t| t.resolved_extent(render, display))
    }

    fn reserve_variant(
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
            progs.reserve(prep, config.samples)?;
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
            post.reserve(prep, render, resolved, display)?;
        }
        if let Some(progs) = &self.temporal {
            if !matches!(
                config.samples,
                sashiko_renderer_core::graph::SampleCount::X1
            ) {
                return Err("temporal reconstruction requires single-sample depth".into());
            }
            progs.reserve(prep, render, resolved)?;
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
        if resolved != display || (self.film.is_some() && render != display) {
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

    fn output(&self) -> Result<&output::OutputPrograms, GraphError> {
        self.output
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("frame requires imported output programs"))
    }

    fn display(&self) -> PipelineResult<&output::DisplayPrograms> {
        self.display
            .as_ref()
            .ok_or_else(|| "camera display requires imported display programs".into())
    }
}

/// Standard drawing context for a camera. A frame borrows it until submission or cancellation.
pub struct Renderer {
    world: Option<Box<crate::world::State>>,
    temporal: Option<Box<crate::passes::temporal::History>>,
    config: StandardConfig,
    programs: FramePrograms,
    drawing: SceneRenderer,
    eye: Option<output::exposure::Eye>,
    captures: Box<[CaptureSlot]>,
    capture_exposure: Option<DisplayExposure>,
    capture_metrics: Option<sashiko_renderer_core::profiling::SubmissionMetrics>,
    camera: CameraView,
    scene_extent: Option<[u32; 2]>,
    working_set: Preparation,
    host: Preparation,
    destination: FrameDestination,
}

impl crate::pipeline::AssetTarget for Renderer {
    type Device = Runtime;
    fn asset_renderer(&mut self) -> &mut SceneRenderer {
        &mut self.drawing
    }
}

impl Renderer {
    /// Prepare shared scene, Graph and command-recording jobs on the host team.
    pub fn prepare_jobs(
        &mut self,
        jobs: impl Into<sashiko_renderer_core::jobs::SharedJobs>,
    ) -> PipelineResult<()> {
        self.drawing.prepare_jobs(jobs)
    }
    fn prepare<'a>(
        camera: CameraView,
        mut config: StandardConfig,
        scene_extent: Option<[u32; 2]>,
        assets: SceneAssets<'a>,
        destination: FrameDestination,
        frames_in_flight: NonZeroUsize,
        programs: &FramePrograms,
    ) -> PipelineResult<PreparedSetup<'a>> {
        let canvas = &programs.canvas;
        let scene = CameraView {
            extent: programs.render_extent(camera.extent, scene_extent),
            ..camera
        };
        let mut extents = vec![scene.extent];
        if scene_extent.is_none() {
            for &option in &programs.scale_options {
                let size = option.extent(camera.extent);
                if !extents.contains(&size) {
                    extents.push(size);
                }
            }
        }
        config.extent = scene.extent;
        if let Some(shaders) = &programs.pbr {
            config.shader_assets = shaders.clone();
        }
        if let Some(p) = &programs.post {
            if p.depth_required()
                && (config.samples != sashiko_renderer_core::graph::SampleCount::X1
                    || matches!(
                        camera.camera.projection(),
                        crate::pbr::Projection::Orthographic
                    ))
            {
                return Err(
                    "screen space geometry effects require perspective and 1x depth".into(),
                );
            }
            config.shader_assets.set_surfaces(p.surface_count());
        }
        let mut group = CameraGroup::standard_with_extents(
            scene,
            destination.programs(),
            config.clone(),
            extents[1..].to_vec(),
        );
        group.output = None;
        let mut setup = RendererSetup::new(group);
        setup.frames_in_flight = frames_in_flight;
        // Small scenes commonly load the first models after showing their UI.
        // Reserve instance operands here; geometry sizes are known at model load.
        setup.additional_objects = 16usize
            .saturating_sub(assets.draws)
            .max(assets.streaming_slots);
        let mut plan = setup.prepare(assets)?;
        let [w, h] = camera.extent;
        let target = ImageDesc::rgba8(w, h);
        let readback_size =
            if programs.film.is_some() && matches!(destination, FrameDestination::Capture(_)) {
                let film = ImageDesc::rgba16_float(scene.extent[0], scene.extent[1]);
                let output = ImageDesc::rgba16_float(w, h);
                if crate::pipeline::transfer_footprint(film)?
                    > crate::pipeline::transfer_footprint(output)?
                {
                    film
                } else {
                    output
                }
            } else {
                target
            };
        #[cfg(feature = "window-capture")]
        let depth = {
            // Prepared scales are monotone in both axes. Paired capture uses a
            // separate readback even when the display is larger than the scene.
            let [w, h] = *extents.iter().max().expect("one or more render extents");
            ImageDesc::depth32(w, h)
        };
        #[cfg(feature = "window-capture")]
        let readback_size = {
            if crate::pipeline::transfer_footprint(depth)?
                > crate::pipeline::transfer_footprint(readback_size)?
            {
                depth
            } else {
                readback_size
            }
        };
        if let Some(settings) = config.display {
            output::exposure::prepare(&mut plan, settings, programs.display()?)?;
        }
        if config.display.is_some() {
            plan.reserve_readback(EXPOSURE_READBACK, ImageDesc::rgba16_float(1, 1))?;
        }
        let prep = plan.preparation_mut();
        let variants = extents
            .iter()
            .map(|&render| {
                programs.reserve_variant(frames_in_flight, render, camera.extent, &config)
            })
            .collect::<PipelineResult<Vec<_>>>()?;
        prep.add_alternatives(&variants.iter().collect::<Vec<_>>())?;
        if canvas.image.is_some() {
            prep.reserve_sampler(canvas::IMAGE_SAMPLER);
        }
        if programs.film.is_some() {
            prep.reserve_sampler(output::BACKDROP_SAMPLER);
        }
        prep.reserve_sampler(output::TONE_MAP_SAMPLER);
        let output = programs.output()?;
        let encoding = destination.encoding(config.fxaa);
        if output.options() != encoding {
            return Err("SDR shader differs from the frame destination or FXAA setting".into());
        }
        prep.reserve_sampler(encoding.sampler());
        prep.reserve_transient_image(LINEAR, ImageDesc::rgba16_float(w, h))?;
        prep.reserve_raster_pass(TONE_MAP, SampleCount::X1, |pass| {
            pass.attachment()?;
            pass.draws(&output.tone_pipeline().program, 1)
        })?;
        if let Some(film) = &programs.film {
            prep.add_graph_requirements(
                sashiko_renderer_core::capacity::GraphRequirements::imports(
                    "material texture",
                    1,
                    1,
                )?,
            )?;
            prep.reserve_raster_pass(TONE_MAP, SampleCount::X1, |pass| {
                pass.attachment()?;
                pass.draws(&film.0, 1)
            })?;
        }
        prep.reserve_raster_pass("canvas", SampleCount::X1, |pass| {
            pass.attachment()?;
            for program in [&canvas.image, &canvas.fill].into_iter().flatten() {
                pass.draws(program, 256)?;
            }
            Ok(())
        })?;
        prep.reserve_raster_pass(TRANSFER, SampleCount::X1, |pass| {
            pass.transient_attachment(OUTPUT, target)?;
            pass.draws(&output.sdr_pipeline().program, 1)
        })?;
        match destination {
            FrameDestination::Capture(_) => {
                plan.reserve_readback(READBACK, readback_size)?;
            }
            // Each outstanding present may still lease its source after the render
            // submission completes. The next Graph needs its own writable output.
            #[cfg(all(
                windows,
                feature = "presentation",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            FrameDestination::Window(config) => prep.reserve_image(target, config.max_frames)?,
            #[cfg(all(
                windows,
                feature = "presentation",
                feature = "window-capture",
                any(feature = "vulkan", feature = "d3d12")
            ))]
            FrameDestination::CaptureWindow(presentation, paired) => {
                prep.reserve_image(target, presentation.max_frames)?;
                plan.reserve_readback(READBACK, readback_size)?;
                if paired {
                    plan.reserve_readback(PAIRED_DEPTH, depth)?;
                }
            }
        }
        Ok(plan)
    }

    pub fn headless(
        backend: RuntimeConfig,
        camera: CameraView,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<Self> {
        Self::headless_with(backend, camera, assets, NonZeroUsize::MIN, |_| Ok(()))
    }

    /// Prepare host passes and capacity for overlapping frame and asset submissions.
    pub fn headless_with(
        backend: RuntimeConfig,
        camera: CameraView,
        assets: SceneAssets<'_>,
        frames_in_flight: NonZeroUsize,
        configure: impl FnOnce(&mut Preparation) -> Result<(), GraphError>,
    ) -> PipelineResult<Self> {
        Self::headless_configured(
            backend,
            camera,
            StandardConfig::new(camera.extent),
            assets,
            frames_in_flight,
            configure,
        )
    }

    pub fn headless_configured(
        backend: RuntimeConfig,
        camera: CameraView,
        config: StandardConfig,
        assets: SceneAssets<'_>,
        frames_in_flight: NonZeroUsize,
        configure: impl FnOnce(&mut Preparation) -> Result<(), GraphError>,
    ) -> PipelineResult<Self> {
        Self::headless_with_programs(
            backend,
            camera,
            config,
            GeometryPrograms::Forward,
            assets,
            frames_in_flight,
            configure,
        )
    }

    pub fn headless_with_programs(
        backend: RuntimeConfig,
        camera: CameraView,
        config: StandardConfig,
        programs: GeometryPrograms,
        mut assets: SceneAssets<'_>,
        frames_in_flight: NonZeroUsize,
        configure: impl FnOnce(&mut Preparation) -> Result<(), GraphError>,
    ) -> PipelineResult<Self> {
        let agx_lut = assets.agx_lut;
        let frame_programs = std::mem::take(&mut assets.frame_programs);
        let destination = FrameDestination::Capture(programs);
        let mut plan = Self::prepare(
            camera,
            config.clone(),
            None,
            assets,
            destination.clone(),
            frames_in_flight,
            &frame_programs,
        )?;
        let host = Self::prepare_host(&mut plan, configure)?;
        let working_set = Self::base_working_set(&plan)?;
        let mut drawing = plan.build(backend)?;
        let eye = config
            .display
            .map(|s| {
                output::exposure::Eye::new(&mut drawing, s, agx_lut, frame_programs.display()?)
            })
            .transpose()?;
        Ok(Self {
            config,
            world: frame_programs
                .world
                .as_ref()
                .map(|_| crate::world::State::new())
                .transpose()?,
            temporal: frame_programs
                .temporal
                .as_ref()
                .map(crate::passes::temporal::History::prepared),
            programs: frame_programs,
            eye,
            drawing,
            capture_metrics: None,
            capture_exposure: None,
            captures: (0..frames_in_flight.get())
                .map(|_| CaptureSlot::default())
                .collect(),
            camera,
            scene_extent: None,
            working_set,
            host,
            destination,
        })
    }

    fn prepare_host(
        plan: &mut PreparedSetup<'_>,
        configure: impl FnOnce(&mut Preparation) -> Result<(), GraphError>,
    ) -> PipelineResult<Preparation> {
        let mut host = Preparation::new(plan.preparation().frames_in_flight());
        configure(&mut host)?;
        plan.preparation_mut()
            .add_requirements(host.graph_requirements(), host.working_set())?;
        Ok(host)
    }

    /// Choose automatic metering or an explicit EV at runtime. The first
    /// automatically metered frame after switching acquires the current scene.
    pub fn set_exposure_mode(&mut self, mode: output::ExposureMode) -> Result<(), GraphError> {
        let eye = self
            .eye
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("camera display was not prepared"))?;
        let settings = output::CameraDisplay {
            mode,
            ..eye.settings
        };
        settings.validate()?;
        if eye.settings.mode != mode {
            eye.cut = true;
            eye.locked = false;
        }
        eye.settings = settings;
        Ok(())
    }
    /// Freeze or resume the adapted exposure, retaining the current EV on unlock.
    pub fn lock_exposure(&mut self, locked: bool) {
        if let Some(eye) = &mut self.eye {
            eye.locked = locked;
        }
    }
    /// Update compensation in stops. Requires camera display processing.
    pub fn set_exposure_compensation(&mut self, ev: f32) -> Result<(), GraphError> {
        let eye = self
            .eye
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("camera display was not prepared"))?;
        let settings = output::CameraDisplay {
            compensation_ev: ev,
            ..eye.settings
        };
        settings.validate()?;
        eye.settings = settings;
        Ok(())
    }
    /// Update projection or viewpoint at the prepared resolution.
    pub fn set_camera(&mut self, view: crate::pbr::ViewInput) {
        self.camera.camera = view;
    }
    /// Set a discontinuous camera transform and discard prior temporal reuse.
    pub fn cut_camera(&mut self, view: crate::pbr::ViewInput) -> PipelineResult<()> {
        if let Some(w) = &mut self.world {
            w.cut();
        }
        self.drawing.camera_cut(self.camera.id)?;
        if let Some(h) = self.temporal.as_mut() {
            h.cut();
        }
        if let Some(eye) = &mut self.eye {
            eye.cut = true;
        }
        self.set_camera(view);
        Ok(())
    }

    /// Reconfigure an existing camera at a resolution or scene change boundary.
    /// Return outstanding captures first. Registered geometry stays on the device.
    pub fn reconfigure(
        &mut self,
        camera: CameraView,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<()> {
        self.configure_view(camera, self.scene_extent, assets)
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
        self.configure_view(self.camera, extent, assets)
    }

    fn configure_view(
        &mut self,
        camera: CameraView,
        scene_extent: Option<[u32; 2]>,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<()> {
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
            let compatible = camera.id == self.camera.id
                && camera.extent == self.camera.extent
                && old != new
                && self.programs.resolved_extent(old, camera.extent)
                    == self.programs.resolved_extent(new, camera.extent);
            if !compatible && let Some(h) = self.temporal.as_mut() {
                h.close(self.drawing.runtime())?;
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

    fn base_working_set(plan: &PreparedSetup<'_>) -> PipelineResult<Preparation> {
        let mut base = Preparation::new(plan.preparation().frames_in_flight());
        base.add_working_set(plan.preparation().working_set())?;
        Ok(base)
    }

    /// Read runtime limits and backend telemetry at observation boundaries.
    pub fn runtime_info(&mut self) -> &Runtime {
        self.drawing.runtime()
    }

    /// Add a texture reservation at an explicit capacity-change boundary.
    pub fn prepare_texture(
        &mut self,
        name: &str,
        desc: ImageDesc,
        simultaneous: usize,
    ) -> PipelineResult<()> {
        let extend = |old: &Preparation| -> PipelineResult<Preparation> {
            let mut next = Preparation::new(old.frames_in_flight());
            next.add_requirements(old.graph_requirements(), old.working_set())?;
            crate::pipeline::reserve_texture_upload(&mut next, name, desc, simultaneous)?;
            Ok(next)
        };
        let host = extend(&self.host)?;
        let working_set = extend(&self.working_set)?;
        self.drawing.prepare_texture(name, desc, simultaneous)?;
        self.host = host;
        self.working_set = working_set;
        Ok(())
    }

    /// Upload the static surface pages and the corresponding dynamic probe volume.
    pub fn load_surface_lighting(
        &mut self,
        surfaces: &crate::pbr::SurfaceLightmaps,
        reflections: Option<&crate::pbr::ReflectionProbes>,
    ) -> PipelineResult<crate::pipeline::ResidentBakedLighting> {
        self.drawing.load_surface_lighting(surfaces, reflections)
    }

    /// Prepare baked diffuse and specular lighting on this renderer's device.
    pub fn load_probe_lighting(
        &mut self,
        assets: crate::pipeline::ProbeLighting<'_>,
    ) -> PipelineResult<crate::pipeline::ResidentBakedLighting> {
        self.drawing.load_probe_lighting(assets)
    }

    /// Prepare geometry, materials, and local light capacity at a scene change. Supply the active
    /// model selection. Subsequent pose changes use only the scene input.
    pub fn prepare_scene(
        &mut self,
        assets: SceneAssets<'_>,
    ) -> Result<(), crate::AssetPrepareError> {
        self.prepare_scene_inner(assets).map_err(Into::into)
    }
    fn prepare_scene_inner(&mut self, assets: SceneAssets<'_>) -> PipelineResult<()> {
        use crate::material::MaterialInstance;
        use std::collections::HashSet;
        let mut meshes = HashSet::new();
        let mut materials = HashSet::new();
        let mut uniforms = 0;
        let mut transforms = 0;
        let mut casters = assets.preloaded_pairs;
        let mut new_program = false;
        for object in assets.objects.iter() {
            meshes.insert(object.mesh);
            let material = assets.materials.get(object.material)?;
            if self.config.virtual_shadows.is_some()
                && self.config.shadows.is_some()
                && object.casts_shadow
            {
                crate::pipeline::material_casts_shadow(material, true)?;
            }
            casters += usize::from(object.casts_shadow);
            transforms += usize::from(matches!(material, MaterialInstance::Pbr(_)));
        }
        meshes.extend(assets.extra_meshes.iter().copied());
        for material in assets
            .objects
            .iter()
            .map(|o| o.material)
            .chain(assets.extra_materials.iter().copied())
        {
            if !materials.insert(material) {
                continue;
            }
            match assets.materials.get(material)? {
                MaterialInstance::Pbr(_) => uniforms += 1,
                MaterialInstance::Custom(m) => {
                    new_program |= !self.drawing.definitions.contains(m.definition())
                }
                _ => {}
            }
        }
        // Asset loading can introduce new techniques or more independent objects
        // than the initial scene. Negotiate the change before publishing its assets.
        let limits = self.drawing.limits;
        if new_program
            || assets.shadow_count()? > limits.max_indirect_shadow_capsules
            || assets.draws > limits.max_draws
            || assets
                .objects
                .iter()
                .filter(|o| o.placement().is_some())
                .count()
                .min(assets.draws)
                > limits.max_lightmapped_draws
            || materials.len() > limits.max_materials
            || transforms.min(assets.draws) > limits.max_transforms
            || casters.min(assets.draws) > limits.max_shadow_casters
            || assets.lights.len() > limits.max_local_lights
            || assets
                .lights
                .iter()
                .filter_map(crate::pbr::LocalLight::shadow_emitter)
                .count()
                > limits.max_shadowed_rect_lights
        {
            return self.reconfigure(self.camera, assets);
        }
        let mut active = Preparation::new(self.working_set.frames_in_flight());
        active.add_working_set(self.working_set.working_set())?;
        let upload = meshes
            .iter()
            .try_fold(0u64, |bytes, &mesh| -> Result<_, GraphError> {
                Ok(bytes.saturating_add(assets.meshes.geometry(mesh)?.byte_len()))
            })?
            .min(self.drawing.mesh_upload_budget());
        assets
            .meshes
            .reserve_selection(&mut active, meshes.into_iter())?;
        assets.meshes.reserve_poses(&mut active, &assets.objects)?;
        active.reserve_buffer(crate::pbr::MaterialUniform::DESC, uniforms)?;
        assets.meshes.collect_gpu(self.drawing.runtime())?;
        assets.materials.collect_gpu(self.drawing.runtime())?;
        let material_bytes = uniforms
            .checked_mul(crate::passes::pbr::MATERIAL_BYTES)
            .ok_or("material upload overflow")?;
        let transfer = upload.max(material_bytes as u64);
        active.add_graph_requirements(sashiko_renderer_core::capacity::GraphRequirements {
            upload_bytes: usize::try_from(transfer)?,
            passes: uniforms,
            resources: uniforms,
            accesses: uniforms,
            ..Default::default()
        })?;
        self.drawing
            .replace_resource_reservations(active, transfer)?;
        self.drawing.prepare_assets_inner(assets)
    }

    /// Record a physical RGBA16F measurement with unity storage gain, including
    /// when a display recipe is active. A display gain could clip physical values
    /// before readback, so select the film output before drawing geometry.
    pub fn begin_linear_frame(&mut self) -> PipelineResult<Frame<'_>> {
        if self.programs.film.is_none() || !matches!(self.destination, FrameDestination::Capture(_))
        {
            return Err("linear capture requires a prepared headless film output".into());
        }
        self.begin_frame_for_output(true)
    }

    pub fn begin_frame(&mut self) -> PipelineResult<Frame<'_>> {
        self.begin_frame_for_output(false)
    }

    fn begin_frame_for_output(&mut self, film_capture: bool) -> PipelineResult<Frame<'_>> {
        self.poll_abandoned_captures()?;
        // Application-defined color shaders have no standard radiance output ABI.
        let standard_radiance = self.drawing.definitions.is_empty();
        let extent = self.render_extent();
        let recording = self.drawing.begin_frame()?;
        Ok(Frame {
            programs: &self.programs,
            recording,
            captures: &mut self.captures,
            camera: CameraView {
                extent,
                ..self.camera
            },
            output_extent: self.camera.extent,
            film_capture,
            #[cfg(feature = "vfx")]
            vfx_overlays: 0,
            linear: None,
            raw_film: None,
            post: None,
            standard_radiance,
            world: self.world.as_deref_mut().map(crate::world::State::begin),
            temporal: self
                .temporal
                .as_deref_mut()
                .map(crate::passes::temporal::History::begin),
            eye: self.eye.as_mut(),
            update: None,
            delta: None,
            scene_scale: None,
            #[cfg(feature = "window-capture")]
            depth: None,
        })
    }

    pub fn into_runtime(mut self) -> PipelineResult<Runtime> {
        if let Some(w) = &mut self.world {
            w.close(self.drawing.runtime())?;
        }
        if let Some(eye) = &mut self.eye {
            eye.close(self.drawing.runtime())?;
        }
        if let Some(h) = self.temporal.as_mut() {
            h.close(self.drawing.runtime())?;
        }
        self.drawing.into_runtime()
    }

    /// Retire completed captures whose tickets were dropped. Live tickets and
    /// other submissions remain available to their owners. Never waits for the GPU.
    /// Returns the number of abandoned captures still pending on the GPU.
    pub fn poll_abandoned_captures(&mut self) -> PipelineResult<usize> {
        let mut pending = 0;
        for slot in &mut self.captures {
            if let Some(id) = slot.frame
                && slot.abandoned.load(Ordering::Acquire)
            {
                if let Some(mut completion) =
                    self.drawing.runtime().wait_for_frame(id, Duration::ZERO)?
                {
                    slot.frame = None;
                    slot.abandoned.store(false, Ordering::Relaxed);
                    resolve_feedback(&mut self.eye, slot.feedback.take(), &mut completion)?;
                } else {
                    pending += 1;
                }
            }
        }
        Ok(pending)
    }

    /// Enable native Graph timestamps on subsequent headless submissions.
    pub fn set_capture_profiling(&mut self, enabled: bool) -> PipelineResult<()> {
        self.drawing.runtime().set_profiling(enabled)?;
        Ok(())
    }

    /// Metrics for the most recently completed capture, when profiling was enabled.
    pub fn last_capture_metrics(
        &self,
    ) -> Option<sashiko_renderer_core::profiling::SubmissionMetrics> {
        self.capture_metrics
    }

    /// Exposure of the most recently consumed display capture.
    pub fn last_capture_exposure(&self) -> Option<DisplayExposure> {
        self.capture_exposure
    }
    pub fn read_capture(
        &mut self,
        capture: &Capture,
        bytes: &mut [u8],
        timeout: Duration,
    ) -> PipelineResult<bool> {
        let Some(slot) = self.captures.get_mut(capture.slot) else {
            return Err("unknown capture ticket".into());
        };
        if slot.frame != Some(capture.frame) || !Arc::ptr_eq(&slot.abandoned, &capture.abandoned) {
            return Err("capture belongs to another renderer or has already been read".into());
        }
        let [w, h] = capture.extent;
        if usize::try_from(u64::from(w) * u64::from(h))
            .ok()
            .and_then(|n| n.checked_mul(capture.texel_bytes))
            != Some(bytes.len())
        {
            return Err("capture buffer has the wrong extent".into());
        }
        let Some(mut result) = self
            .drawing
            .runtime()
            .wait_for_frame(capture.frame, timeout)?
        else {
            return Ok(false);
        };
        // The runtime has transferred this completion, even if reading it fails.
        capture.consumed.store(true, Ordering::Relaxed);
        slot.frame = None;
        self.capture_metrics = result.metrics().copied();
        let measured = resolve_feedback(&mut self.eye, slot.feedback.take(), &mut result)?;
        self.capture_exposure = measured.filter(|_| capture.report_exposure);
        result.readback_into(capture.pixels, bytes)?;
        Ok(true)
    }
}

fn resolve_feedback(
    eye: &mut Option<output::exposure::Eye>,
    info: Option<ExposureReadback>,
    result: &mut sashiko_renderer_core::runtime::FrameCompletion,
) -> PipelineResult<Option<DisplayExposure>> {
    let Some(info) = info else { return Ok(None) };
    let exposure = info.resolve(result)?;
    if info.pixels.is_some()
        && let Some(eye) = eye
    {
        eye.receive(info.sequence, exposure.base_ev);
    }
    Ok(Some(exposure))
}

#[derive(Default)]
struct CaptureSlot {
    feedback: Option<ExposureReadback>,
    frame: Option<FrameId>,
    // Allocated once per slot. A ticket can signal abandonment from any thread.
    abandoned: Arc<AtomicBool>,
}

/// Dropping an unread ticket schedules its result for nonblocking collection.
#[must_use]
pub struct Capture {
    report_exposure: bool,
    frame: FrameId,
    pixels: PassHandle,
    extent: [u32; 2],
    texel_bytes: usize,
    abandoned: Arc<AtomicBool>,
    consumed: AtomicBool,
    slot: usize,
}
impl Capture {
    pub fn extent(&self) -> [u32; 2] {
        self.extent
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        if !self.consumed.load(Ordering::Relaxed) {
            self.abandoned.store(true, Ordering::Release);
        }
    }
}

pub struct Frame<'a> {
    world: Option<&'a mut crate::world::State>,
    #[cfg(feature = "vfx")]
    vfx_overlays: usize,
    temporal: Option<&'a mut crate::passes::temporal::History>,
    programs: &'a FramePrograms,
    eye: Option<&'a mut output::exposure::Eye>,
    update: Option<output::exposure::Update>,
    raw_film: Option<ImageHandle>,
    post: Option<crate::passes::post::CameraEffects>,
    standard_radiance: bool,
    delta: Option<f32>,
    scene_scale: Option<f32>,
    #[cfg(feature = "window-capture")]
    depth: Option<ImageHandle>,
    recording: SceneFrame<'a>,
    captures: &'a mut [CaptureSlot],
    camera: CameraView,
    output_extent: [u32; 2],
    film_capture: bool,
    linear: Option<ImageHandle>,
}

impl Frame<'_> {
    /// Set this frame's optional cloud layer and horizontal displacement in metres.
    /// Ignored without temporal programs.
    pub fn set_clouds(
        &mut self,
        layer: crate::passes::temporal::CloudLayer,
        displacement: [f32; 2],
    ) -> Result<(), GraphError> {
        if let Some(h) = self.temporal.as_mut() {
            h.set_clouds(layer, displacement)?;
        }
        Ok(())
    }

    /// Use daylight scattering on depth-clear pixels, surfaces and clouds for this frame.
    /// Ignored without temporal programs.
    pub fn set_atmosphere(&mut self, atmosphere: crate::passes::temporal::Atmosphere) {
        if let Some(h) = self.temporal.as_mut() {
            h.atmosphere = Some(atmosphere);
        }
    }

    /// Reject temporal history for animated shading or alpha blending
    /// without usable motion. Supply an initialized, render-sized RGBA8
    /// image in this frame's graph. Red 0 preserves normal confidence,
    /// red 1 uses only the current frame. The mask expires with the frame.
    pub fn set_temporal_reactivity(&mut self, mask: ImageHandle) -> Result<(), GraphError> {
        if self.film_capture
            || self.linear.is_some()
            || !self
                .programs
                .temporal
                .as_ref()
                .is_some_and(|p| p.reconstructs())
        {
            return Err(GraphError::invalid_input(
                "set reactivity before temporal reconstruction",
            ));
        }
        let history = self
            .temporal
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("missing temporal state"))?;
        history.reactive = Some(mask);
        Ok(())
    }

    /// Supply up to 32 deformed unit spheres in stable order before drawing.
    /// Skin segments use these approximate motion volumes for reprojection.
    /// Cut the camera when reassigning indices. Ignored without temporal programs.
    pub fn set_motion_volumes(
        &mut self,
        transforms: &[crate::pbr::Transform],
    ) -> Result<(), GraphError> {
        if let Some(h) = self.temporal.as_mut() {
            h.set_pose(transforms)?;
        }
        Ok(())
    }
    /// Set a validated per-view profile before recording the scene.
    pub fn set_post_process(
        &mut self,
        camera: crate::passes::post::CameraEffects,
    ) -> Result<(), GraphError> {
        if self.programs.post.is_none() || self.linear.is_some() || self.film_capture {
            return Err(GraphError::invalid_input(
                "set camera effects before drawing a prepared display view",
            ));
        }
        let eye = self
            .eye
            .as_mut()
            .ok_or_else(|| GraphError::invalid_input("missing display curve"))?;
        let s = camera.settings();
        let mode = if s.auto_exposure {
            output::ExposureMode::Auto
        } else {
            output::ExposureMode::Fixed(s.exposure_ev)
        };
        if eye.settings.mode != mode {
            eye.cut = true;
            eye.locked = false;
        }
        eye.settings.mode = mode;
        eye.settings.compensation_ev = s.compensation_ev;
        self.post = Some(camera);
        Ok(())
    }
    /// Use the simulation clock for replayable exposure adaptation.
    pub fn set_display_delta(&mut self, elapsed: Duration) {
        self.delta = Some(elapsed.as_secs_f32());
    }
    /// Before drawing the scene, stage one page and return instance bytes
    /// transferred this frame. A cancelled recording never publishes a revision.
    pub fn set_world(
        &mut self,
        page: &crate::world::WorldPage,
        view: crate::world::WorldView,
    ) -> Result<usize, GraphError> {
        let (Some(w), Some(p)) = (self.world.as_deref_mut(), self.programs.world.as_ref()) else {
            return Err(GraphError::invalid_input("world programs not prepared"));
        };
        if self.linear.is_some() {
            return Err(GraphError::invalid_input("set world before scene"));
        }
        w.update(self.recording.graph(), p, page, view)
    }

    /// Stable display and overlay dimensions, independent of 3D raster size.
    pub fn output_extent(&self) -> [u32; 2] {
        self.output_extent
    }

    /// Camera and actual 3D resolution used for view-dependent extraction and LOD.
    pub fn scene_view(&self) -> &CameraView {
        &self.camera
    }
    pub fn graph(&mut self) -> &mut Graph {
        self.recording.graph()
    }

    fn new_target(&mut self) -> Result<ImageHandle, GraphError> {
        let [w, h] = self.output_extent;
        self.graph().image(LINEAR, ImageDesc::rgba16_float(w, h))
    }

    /// Draw scene-linear geometry and apply the camera exposure before UI compositing.
    pub fn draw_scene(&mut self, input: SceneInput<'_>, exposure: f32) -> Result<(), GraphError> {
        self.scene_output(
            input,
            exposure,
            #[cfg(feature = "vfx")]
            None,
        )
    }

    /// Draw the world, projecting decals before transparent materials and
    /// compositing the remaining effects outside the temporal history.
    #[cfg(feature = "vfx")]
    pub fn draw_scene_vfx(
        &mut self,
        input: SceneInput<'_>,
        exposure: f32,
        layer: &mut crate::vfx::VfxLayer,
        atlas: crate::core::graph::ImageView,
    ) -> Result<(), GraphError> {
        self.scene_output(input, exposure, Some((layer, atlas)))
    }

    /// Draw one logical-pixel layer between any two HUD calls, including
    /// before the first. The optional scissor uses output pixels.
    #[cfg(feature = "vfx")]
    pub fn draw_vfx_overlay(
        &mut self,
        layer: &mut crate::vfx::VfxLayer,
        atlas: crate::core::graph::ImageView,
        logical: [u32; 2],
        clip: Option<crate::core::graph::RasterRect>,
    ) -> Result<(), GraphError> {
        let index = self.vfx_overlays;
        self.vfx_overlays += 1;
        if layer.world.stats().particles == 0 {
            layer.reset_recording();
            return Ok(());
        }
        if self.linear.is_none() {
            self.draw_overlay(&[])?;
        }
        let p = self
            .programs
            .vfx
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("VFX not prepared"))?;
        let g = self.recording.graph();
        let draw = layer.overlay(g, p, atlas, logical, index)?;
        draw.screen(g, self.linear.unwrap(), clip)
    }

    fn scene_output(
        &mut self,
        input: SceneInput<'_>,
        exposure: f32,
        #[cfg(feature = "vfx")] effects: Option<(
            &mut crate::vfx::VfxLayer,
            crate::core::graph::ImageView,
        )>,
    ) -> Result<(), GraphError> {
        if self.eye.is_some()
            && (!exposure.is_normal()
                || exposure <= 0.0
                || exposure > f32::MAX / (65536.0 * 2.0_f32.powi(48)))
        {
            return Err(GraphError::invalid_input(
                "scene exposure is outside the finite camera display range",
            ));
        }
        if self.eye.is_none() {
            output::Exposure::new(exposure, TONE_MAP)?;
        }
        self.draw_with_output(
            input,
            exposure,
            None,
            #[cfg(feature = "vfx")]
            effects,
        )
    }

    /// Composite geometry rendered over transparent black with the source sky
    /// and apply the physical camera's linear response before display encoding.
    pub fn draw_film(
        &mut self,
        input: SceneInput<'_>,
        film: output::FilmOutput<'_>,
    ) -> Result<(), GraphError> {
        let program = self
            .programs
            .film
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("film composite was not prepared"))?;
        self.draw_with_output(
            input,
            1.,
            Some((film, program)),
            #[cfg(feature = "vfx")]
            None,
        )
    }

    fn draw_with_output(
        &mut self,
        input: SceneInput<'_>,
        scale: f32,
        mut film: Option<(output::FilmOutput<'_>, &output::FilmProgram)>,
        #[cfg(feature = "vfx")] effects: Option<(
            &mut crate::vfx::VfxLayer,
            crate::core::graph::ImageView,
        )>,
    ) -> Result<(), GraphError> {
        if self.linear.is_some() {
            return Err(GraphError::invalid_input(
                "draw the main scene before its overlays",
            ));
        }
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
            eye.pre_exposure(scale, input.sun)
        } else {
            scale.clamp(2.0_f32.powi(-24), 2.0_f32.powi(24))
        };
        camera.camera.pre_exposure = gain;
        if !self.film_capture && self.temporal.is_some() {
            camera.camera = camera.camera.unit_clip_depth()?;
        }
        #[cfg(feature = "vfx")]
        let stable = camera.camera;
        if !self.film_capture
            && let (Some(h), Some(progs)) = (self.temporal.as_mut(), &self.programs.temporal)
        {
            camera.camera = h.project(camera.camera, camera.extent, resolved, progs)?;
        }
        #[cfg(feature = "vfx")]
        let vfx = if let Some((layer, atlas)) = effects.and_then(|(layer, atlas)| {
            layer.reset_recording();
            (layer.world.stats().particles > 0).then_some((layer, atlas))
        }) {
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
            let air = self.temporal.as_ref().and_then(|h| h.atmosphere);
            Some(layer.world(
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
                ),
                input.sun,
                air,
            )?)
        } else {
            None
        };
        #[cfg(feature = "vfx")]
        let input = {
            let mut input = input;
            input.decals = vfx.and_then(|d| d.decals());
            input
        };
        let post = self
            .programs
            .post
            .as_ref()
            .zip(self.post)
            .map(|(p, settings)| {
                let g = self.recording.graph();
                let motion = self
                    .temporal
                    .as_deref()
                    .map(|h| h.motion_context())
                    .unwrap_or((None, [0.; 2], g.graph_id(), [0.; 2]));
                p.begin(g, settings, camera.camera, input.sun, motion)
            })
            .transpose()?;
        let mut input = input;
        input.post = post;
        if let (Some(w), Some(p)) = (self.world.as_deref_mut(), self.programs.world.as_ref()) {
            input.world = w.prepare_draw(
                self.recording.graph(),
                p,
                camera.camera,
                input.sun,
                camera.extent,
                self.temporal.as_deref().map_or(0., |h| h.coverage_phase()),
            )?;
        }
        let images = self.recording.draw_scene(&camera, input)?;
        #[cfg(feature = "window-capture")]
        {
            self.depth = images.depth;
        }
        self.scene_scale = Some(scale);
        // The film pass consumes coverage in alpha. Motion and temporal
        // reconstruction subsequently reuse alpha for exposure and depth.
        let physical = film.is_some();
        let (hdr, velocity) = if !self.film_capture
            && let (Some(h), Some(progs)) = (self.temporal.as_mut(), &self.programs.temporal)
        {
            let (hdr, mv) = self.recording.with_geometry(input, |g, scene| {
                let source = if let Some((mut film, program)) = film.take() {
                    film.light_scale *= gain;
                    film.shift_rays(h.raster_shift());
                    let image = g.image(output::exposure::FILM, g.image_desc(images.color)?)?;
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
                    images
                        .depth
                        .ok_or_else(|| GraphError::invalid_input("missing temporal depth"))?,
                    (source, Some(scene)),
                )
            })?;
            (hdr, Some(mv))
        } else {
            (images.color, None)
        };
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
                let target = if resolved == camera.extent {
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
        if self.film_capture {
            self.raw_film = Some(hdr);
        }
        let hdr = if let Some(p) = &post {
            p.hdr(self.recording.graph(), hdr)?
        } else {
            hdr
        };
        let view = self.graph().image_view(hdr, 0, 0)?;
        let scaled = resolved != self.output_extent;
        let target = if scaled {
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
                self.raw_film = Some(image);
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
        } else if physical {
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
        if scaled {
            let image = self.graph().image_view(target, 0, 0)?;
            let [w, h] = self.output_extent;
            self.draw_overlay(&[Layer {
                rect: sashiko_renderer_core::graph::RasterRect::new(0, 0, w, h),
                clip: None,
                paint: canvas::Paint::Image(image),
            }])?;
        } else {
            self.linear = Some(target);
        }
        if let Some(p) = post {
            self.linear = Some(p.display(self.recording.graph(), self.linear.unwrap())?);
        }
        Ok(())
    }

    /// Draw premultiplied layers at output resolution. A UI-only frame starts clear.
    pub fn draw_overlay(&mut self, layers: &[Layer]) -> Result<(), GraphError> {
        let (target, load) = match self.linear {
            Some(target) => (target, LoadOp::Load),
            None => (self.new_target()?, LoadOp::Clear([0., 0., 0., 1.])),
        };
        canvas::record_layers(
            self.recording.graph(),
            target,
            load,
            layers,
            self.programs.canvas.image.as_ref(),
            self.programs.canvas.fill.as_ref(),
        )?;
        self.linear = Some(target);
        Ok(())
    }

    fn output(&mut self) -> Result<output::SdrImage, GraphError> {
        if self.linear.is_none() {
            self.draw_overlay(&[])?;
        }
        let linear = self.linear.expect("initialized frame");
        let source = self.graph().image_view(linear, 0, 0)?;
        let [w, h] = self.output_extent;
        let target = self.graph().image(OUTPUT, ImageDesc::rgba8(w, h))?;
        self.programs
            .output()?
            .write_sdr(self.recording.graph(), TRANSFER, source, target)
    }

    fn exposure_readback(&mut self) -> Result<Option<ExposureReadback>, GraphError> {
        let (Some(eye), Some(scale)) = (self.eye.as_ref(), self.scene_scale) else {
            return Ok(None);
        };
        let settings = eye.settings;
        let locked = eye.locked;
        let sequence = eye.sequence + 1;
        let pixels = self
            .update
            .map(|u| self.graph().readback_image(EXPOSURE_READBACK, u.image))
            .transpose()?;
        Ok(Some(ExposureReadback {
            settings,
            sequence,
            locked,
            scale,
            pixels,
        }))
    }
    /// Submit this frame and obtain its sRGB readback ticket without waiting.
    pub fn capture(self) -> PipelineResult<Capture> {
        self.capture_color(None)
    }
    /// Include the metered EV for this specific color capture.
    pub fn capture_with_exposure(mut self) -> PipelineResult<Capture> {
        let exposure = self.exposure_readback()?;
        self.capture_color(exposure)
    }
    fn capture_color(mut self, exposure: Option<ExposureReadback>) -> PipelineResult<Capture> {
        let image = self.output()?.raw_image();
        let extent = self.output_extent;
        self.submit_capture(image, extent, 4, exposure)
    }

    /// Native D32 floating-point values after scene rasterization, before overlays.
    #[cfg(feature = "window-capture")]
    pub fn capture_depth(self) -> PipelineResult<Capture> {
        let image = self
            .depth
            .ok_or("scene did not expose single-sample depth")?;
        let extent = self.camera.extent;
        self.submit_capture(image, extent, 4, None)
    }
    /// Capture the composed linear film as tightly packed RGBA16F, before
    /// display clipping and encoding. Prepared by headless physical-film views.
    pub fn capture_linear(self) -> PipelineResult<Capture> {
        if !self.film_capture {
            return Err("call begin_linear_frame before drawing a linear film capture".into());
        }
        let (image, extent) = match self.raw_film {
            Some(raw) => (raw, self.camera.extent),
            None => (
                self.linear.ok_or("draw the film before capturing it")?,
                self.output_extent,
            ),
        };
        self.submit_capture(image, extent, 8, None)
    }

    fn submit_capture(
        mut self,
        image: ImageHandle,
        extent: [u32; 2],
        texel_bytes: usize,
        exposure: Option<ExposureReadback>,
    ) -> PipelineResult<Capture> {
        let slot = self
            .captures
            .iter()
            .position(|slot| slot.frame.is_none())
            .ok_or("outstanding captures exhaust the prepared frame count")?;
        let report_exposure = exposure.is_some();
        let feedback = if exposure.is_none() && self.update.is_some() {
            self.exposure_readback()?
        } else {
            exposure
        };
        let pixels = self.graph().readback_image(READBACK, image)?;
        let accepted: FrameSubmission = self.recording.submit()?;
        if let Some(w) = self.world {
            w.accept(&accepted)?;
        }
        if let Some(h) = self.temporal {
            h.accept(&accepted)?;
        }
        if let (Some(eye), Some(update)) = (self.eye, self.update) {
            eye.accept(&accepted, update)?;
        }
        self.captures[slot].frame = Some(accepted.id());
        self.captures[slot].feedback = feedback;
        Ok(Capture {
            report_exposure,
            abandoned: Arc::clone(&self.captures[slot].abandoned),
            consumed: AtomicBool::new(false),
            slot,
            frame: accepted.id(),
            pixels,
            extent,
            texel_bytes,
        })
    }
}
