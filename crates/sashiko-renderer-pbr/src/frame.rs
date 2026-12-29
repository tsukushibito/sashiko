//! Standard scene and Canvas composition into a single output.
use crate::core::{
    capacity::Preparation,
    graph::{Graph, GraphError, ImageDesc, ImageHandle, LoadOp, PassHandle, SampleCount},
    runtime::{FrameId, FrameSubmission, Runtime, RuntimeConfig},
};
use crate::scene::ObjectLighting;
use crate::{
    PipelineResult,
    canvas::{self, Layer},
    passes::output::{self, SdrOutput},
    pipeline::{
        CameraGroup, FramePrograms, PreparedSetup, RendererSetup, SceneAssets, SceneFrame,
        SceneInput, SceneRenderer, StandardConfig,
    },
    techniques::GeometryPrograms,
    view::CameraView,
};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

mod composition;
mod history;
pub(crate) use history::ViewHistory;
mod resolution;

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
    /// Present only for the paired capture planes.
    pub scene_depth: Option<([u32; 2], &'a [u8])>,
    #[cfg(feature = "quality-capture")]
    pub quality: Option<crate::quality::QualityCapture<'a>>,
}

#[cfg(feature = "window-capture")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePlane {
    DisplayColor,
    SceneDepth,
    DisplayAndDepth,
    /// Paired display and native depth with additional opaque, CSM and temporal planes.
    /// Requires the native Forward+ AO recipe and a temporal history.
    #[cfg(feature = "quality-capture")]
    Quality,
    /// Native scene pixels after its display pass and before the surface UI.
    SceneColorAndDepth,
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
        result: &mut crate::core::runtime::FrameCompletion,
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
const SURFACE_VIEW: &str = "surface scene view";
const SURFACE_TRANSFER: &str = "surface scene transfer";

#[derive(Clone)]
enum FrameDestination {
    Capture(GeometryPrograms),
    #[cfg(all(
        windows,
        feature = "presentation",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    Window(crate::core::PresentationConfig),
    #[cfg(all(
        windows,
        feature = "presentation",
        feature = "window-capture",
        any(feature = "vulkan", feature = "d3d12")
    ))]
    CaptureWindow(crate::core::PresentationConfig, bool),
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
            _ => GeometryPrograms::Standard,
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

#[cfg(feature = "vfx")]
const VFX_BACKGROUND: &str = "VFX background";

impl FramePrograms {
    fn history(&self, display: [u32; 2]) -> Result<Option<ViewHistory>, GraphError> {
        let motion = self.temporal.as_ref().filter(|_| self.needs_motion_pass());
        if motion.is_none() && self.froxel.is_none() {
            return Ok(None);
        }
        let mut history = ViewHistory::prepared(motion, self.froxel.as_ref(), display)?;
        if self.water.is_some()
            && let Some(t) = &mut history.temporal
        {
            t.water = Some(crate::passes::water::StageHistory::new());
        }
        Ok(Some(history))
    }

    // Fog already composed the atmosphere. Only a consumer of velocities
    // then needs the full resolution motion pass and its two HDR targets.
    fn needs_motion_pass(&self) -> bool {
        self.froxel.is_none()
            || self.temporal.as_ref().is_some_and(|p| p.reconstructs())
            || self.post.as_ref().is_some_and(|p| p.motion_required())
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

    fn create_eye(
        &self,
        drawing: &mut SceneRenderer,
        display: Option<output::CameraDisplay>,
        agx_lut: Option<&[u8]>,
    ) -> PipelineResult<Option<output::exposure::Eye>> {
        let Some(settings) = display else {
            return Ok(None);
        };
        let (_, pool, runtime) = drawing.parts_mut();
        Ok(Some(output::exposure::Eye::new(
            pool,
            runtime,
            settings,
            agx_lut,
            self.display()?,
        )?))
    }
}

/// Standard drawing context for a camera. A frame borrows it until submission or cancellation.
pub struct Renderer {
    world: Option<Box<crate::world::State>>,
    meadow: crate::meadow::History,
    history: Option<ViewHistory>,
    config: StandardConfig,
    programs: FramePrograms,
    drawing: SceneRenderer,
    eye: Option<output::exposure::Eye>,
    captures: Box<[CaptureSlot]>,
    capture_exposure: Option<DisplayExposure>,
    capture_metrics: Option<crate::core::profiling::SubmissionMetrics>,
    camera: CameraView,
    scene_extent: Option<[u32; 2]>,
    working_set: Preparation,
    host: Preparation,
    // A scene owns one set of extra passes. Keep the static host reservations
    // separate so a terrain replacement doesn't append the old probe volume.
    scene_passes: Option<Preparation>,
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
        jobs: impl Into<crate::core::jobs::SharedJobs>,
    ) -> PipelineResult<()> {
        self.drawing.prepare_jobs(jobs)
    }

    /// Configure CPU scene jobs independently of Graph and native recording.
    pub fn prepare_scene_jobs(
        &mut self,
        jobs: impl Into<crate::core::jobs::SharedJobs>,
        min_objects: NonZeroUsize,
    ) -> PipelineResult<()> {
        self.drawing.prepare_scene_jobs(jobs, min_objects)
    }
    // Small scenes commonly load their first models after showing the UI.
    // Reserve instance operands here; geometry sizes are known at model load.
    fn additional_objects(assets: &SceneAssets<'_>) -> usize {
        16usize
            .saturating_sub(assets.draws)
            .max(assets.streaming_slots)
    }
    fn prepare<'a>(
        camera: CameraView,
        config: &mut StandardConfig,
        scene_extent: Option<[u32; 2]>,
        assets: SceneAssets<'a>,
        destination: FrameDestination,
        frames_in_flight: NonZeroUsize,
        programs: &mut FramePrograms,
    ) -> PipelineResult<PreparedSetup<'a>> {
        if scene_extent.is_some_and(|extent| extent.contains(&0)) {
            return Err("3D render extent must be nonzero".into());
        }
        let canvas = &programs.canvas;
        let extents = programs.render_sizes(camera.extent, scene_extent);
        let scene = CameraView {
            extent: extents[0],
            ..camera
        };
        config.extent = scene.extent;
        if let Some(shaders) = programs.pbr.take() {
            config.shader_assets = shaders;
        }
        // Retain the registered layouts across view changes, including frames
        // where a streamed object is absent. Motion uses the same registry.
        config
            .shader_assets
            .register_templates(&assets.templates()?)?;
        if let Some(temporal) = programs.temporal.as_mut() {
            temporal.prepare_materials(&config.shader_assets)?;
        }
        if programs.froxel.is_some()
            && camera.camera.projection() == crate::pbr::Projection::Orthographic
        {
            return Err("froxel fog requires a perspective camera".into());
        }
        config.shader_assets.fog = programs.froxel.is_some();
        config.shader_assets.world = programs.world.is_some();
        config.shader_assets.meadow = programs.meadow.is_some();
        config.shader_assets.meadow_motion = programs.meadow.is_some()
            && config.shader_assets.supports_native_stages()
            && config.samples == crate::core::graph::SampleCount::X1
            && programs.temporal.is_some()
            && programs.needs_motion_pass();
        if let Some(p) = &programs.post {
            if p.depth_required()
                && (config.samples != crate::core::graph::SampleCount::X1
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
        setup.additional_objects = Self::additional_objects(&assets);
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
            let lut =
                output::exposure::prepare(plan.preparation_mut(), settings, programs.display()?)?;
            if let Some((name, desc)) = lut {
                plan.reserve_texture(name, desc)?;
            }
            plan.reserve_readback(EXPOSURE_READBACK, ImageDesc::rgba16_float(1, 1))?;
        }
        let prep = plan.preparation_mut();
        let variants = extents
            .iter()
            .map(|&render| {
                programs.reserve_variant(frames_in_flight, render, camera.extent, config)
            })
            .collect::<PipelineResult<Vec<_>>>()?;
        prep.add_alternatives(&variants.iter().collect::<Vec<_>>())?;
        if canvas.image().is_some() {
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
        if let Some(surface) = canvas.surface() {
            if config.fxaa {
                return Err("a styled surface provides its own scene antialiasing".into());
            }
            prep.reserve_sampler(surface.encoding().sampler());
            prep.reserve_sampler(crate::core::program::SamplerDescriptor::LinearClamp);
            prep.reserve_raster_pass("styled surface", SampleCount::X1, |pass| {
                pass.attachment()?;
                pass.draws(surface.program(), surface.capacity())
            })?;
        }
        prep.reserve_raster_pass(TONE_MAP, SampleCount::X1, |pass| {
            pass.attachment()?;
            pass.draws(&output.tone_pipeline().program, 1)
        })?;
        if let Some(film) = &programs.film {
            prep.add_graph_requirements(crate::core::capacity::GraphRequirements::imports(
                "material texture",
                1,
                1,
            )?)?;
            prep.reserve_raster_pass(TONE_MAP, SampleCount::X1, |pass| {
                pass.attachment()?;
                pass.draws(&film.0, 1)
            })?;
        }
        prep.reserve_raster_pass("canvas", SampleCount::X1, |pass| {
            pass.attachment()?;
            for program in [canvas.image(), canvas.fill()].into_iter().flatten() {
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
                #[cfg(feature = "quality-capture")]
                let readback_size = if programs.temporal.is_some() && programs.needs_motion_pass() {
                    // Motion replaces the usual RGBA8 or D32 readback. Reserve
                    // a single slot for the largest of the three image planes.
                    let mv = ImageDesc::rgba16_float(depth.width, depth.height);
                    if crate::pipeline::transfer_footprint(mv)?
                        > crate::pipeline::transfer_footprint(readback_size)?
                    {
                        mv
                    } else {
                        readback_size
                    }
                } else {
                    readback_size
                };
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
                #[cfg(feature = "quality-capture")]
                if config.shader_assets.quality_capture {
                    window::quality::reserve(
                        &mut plan,
                        window::quality::ShadowCapture::from_config(&config.shadows)?,
                        config.two_pass_occlusion,
                        [depth.width, depth.height],
                        camera.extent,
                    )?;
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
            GeometryPrograms::Standard,
            assets,
            frames_in_flight,
            configure,
        )
    }

    pub fn headless_with_programs(
        backend: RuntimeConfig,
        camera: CameraView,
        mut config: StandardConfig,
        programs: GeometryPrograms,
        mut assets: SceneAssets<'_>,
        frames_in_flight: NonZeroUsize,
        configure: impl FnOnce(&mut Preparation) -> Result<(), GraphError>,
    ) -> PipelineResult<Self> {
        let agx_lut = assets.agx_lut;
        let mut frame_programs = std::mem::take(&mut assets.frame_programs);
        let destination = FrameDestination::Capture(programs);
        let mut plan = Self::prepare(
            camera,
            &mut config,
            None,
            assets,
            destination.clone(),
            frames_in_flight,
            &mut frame_programs,
        )?;
        let host = Self::prepare_host(&mut plan, configure)?;
        let working_set = Self::base_working_set(&plan)?;
        let mut drawing = plan.build(backend)?;
        let eye = frame_programs.create_eye(&mut drawing, config.display, agx_lut)?;
        Ok(Self {
            config,
            world: frame_programs
                .world
                .as_ref()
                .map(|_| crate::world::State::new())
                .transpose()?,
            meadow: Default::default(),
            history: frame_programs.history(camera.extent)?,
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
            scene_passes: None,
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
        self.meadow.cut();
        self.drawing.camera_cut(self.camera.id)?;
        if let Some(h) = self.history.as_mut() {
            h.cut();
        }
        if let Some(eye) = &mut self.eye {
            eye.cut = true;
        }
        self.set_camera(view);
        Ok(())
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
        let mut uniforms = crate::material::MaterialReservations::default();
        let mut transforms = 0;
        let mut casters = assets.preloaded_pairs;
        let mut characters = 0;
        let mut new_program = false;
        for object in assets.objects.iter() {
            meshes.insert(object.mesh);
            let material = assets.materials.get(object.material)?;
            characters += usize::from(crate::pipeline::check_object_material(
                object,
                material,
                self.config.shadows.is_virtual(),
            )?);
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
                MaterialInstance::Pbr(p) => {
                    uniforms.include(p)?;
                    new_program |= p
                        .template()
                        .is_some_and(|t| !self.config.shader_assets.has_template(t));
                }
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
            || uniforms.take_frame_layout() != self.drawing.frame_maps
            || assets.shadow_count()? > limits.max_indirect_shadow_capsules
            || assets.instance_count(assets.draws)? > limits.max_draws
            || assets
                .objects
                .iter()
                .filter(|o| o.placement().is_some())
                .count()
                .min(assets.draws)
                > limits.max_lightmapped_draws
            || materials.len() > limits.max_materials
            || assets.transform_count(
                transforms.min(assets.draws),
                self.config.shadows.is_virtual() && limits.max_shadowed_rect_lights == 0,
            )? > limits.max_transforms
            || (characters > 0
                && assets.instance_count(characters.min(assets.draws))?
                    > limits.max_character_draws)
            || assets.caster_count(casters.min(assets.draws))? > limits.max_shadow_casters
            || assets.lights.as_slice().len() > limits.max_local_lights
            || assets.lights.shadowed_rect_count() > limits.max_shadowed_rect_lights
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
        assets.reserve_poses(&mut active)?;
        let transfer = uniforms.reserve(&mut active, upload)?;
        assets.meshes.collect_gpu(self.drawing.runtime())?;
        assets.materials.collect_gpu(self.drawing.runtime())?;
        self.drawing
            .replace_resource_reservations(active, transfer)?;
        self.drawing.prepare_assets_inner(assets)
    }

    /// Record a physical RGBA16F measurement with unity storage gain, including
    /// when a display recipe is active. A display gain could clip physical values
    /// before readback, so select the film output before drawing geometry.
    /// The measurement leaves display exposure and motion history unchanged.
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
            surface_view: None,
            raw_film: None,
            post: None,
            standard_radiance,
            world: self.world.as_deref_mut().map(crate::world::State::begin),
            meadow: self.meadow.begin(),
            history: self.history.as_mut().map(ViewHistory::begin),
            // A physical measurement neither meters the display nor feeds it back.
            eye: self.eye.as_mut().filter(|_| !film_capture),
            update: None,
            delta: None,
            scene_scale: None,
            #[cfg(feature = "window-capture")]
            depth: None,
            #[cfg(feature = "quality-capture")]
            velocity: None,
        })
    }

    pub fn into_runtime(mut self) -> PipelineResult<Runtime> {
        self.meadow.close(self.drawing.runtime())?;
        if let Some(w) = &mut self.world {
            w.close(self.drawing.runtime())?;
        }
        if let Some(eye) = &mut self.eye {
            eye.close(self.drawing.runtime())?;
        }
        if let Some(h) = self.history.as_mut() {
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
    pub fn last_capture_metrics(&self) -> Option<crate::core::profiling::SubmissionMetrics> {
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
    result: &mut crate::core::runtime::FrameCompletion,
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
    meadow: &'a mut crate::meadow::History,
    #[cfg(feature = "vfx")]
    vfx_overlays: usize,
    history: Option<&'a mut ViewHistory>,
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
    #[cfg(feature = "quality-capture")]
    velocity: Option<ImageHandle>,
    recording: SceneFrame<'a>,
    captures: &'a mut [CaptureSlot],
    camera: CameraView,
    output_extent: [u32; 2],
    film_capture: bool,
    linear: Option<ImageHandle>,
    surface_view: Option<ImageHandle>,
}

impl Frame<'_> {
    /// Set this frame's optional cloud layer and horizontal displacement in metres.
    /// Ignored unless temporal or froxel programs are enabled.
    pub fn set_clouds(
        &mut self,
        layer: crate::passes::temporal::CloudLayer,
        displacement: [f32; 2],
    ) -> Result<(), GraphError> {
        if let Some(h) = self.history.as_mut() {
            h.set_clouds(layer, displacement)?;
        }
        Ok(())
    }

    /// Supply the prepared RGBA8 celestial atlas and this frame's lighting.
    /// Call before drawing, together with set_atmosphere. The image must stay
    /// registered through submission and is shared across display retries.
    pub fn set_sky(
        &mut self,
        sky: sashiko_environment::sky::SkyFrame,
        atlas: &crate::core::graph::ImportImage,
    ) -> Result<(), GraphError> {
        if self.scene_scale.is_some() {
            return Err(GraphError::invalid_input("set sky before drawing"));
        }
        if self.history.is_some() {
            let image = self.graph().import_image("celestial atlas", atlas)?;
            if let Some(h) = self.history.as_mut() {
                h.sky = Some((sky, image));
            }
        }
        Ok(())
    }

    /// Use daylight scattering on depth-clear pixels, surfaces and clouds for this frame.
    /// Ignored unless temporal or froxel programs are enabled.
    pub fn set_atmosphere(&mut self, atmosphere: crate::passes::temporal::Atmosphere) {
        if let Some(h) = self.history.as_mut() {
            h.atmosphere = Some(atmosphere);
        }
    }

    /// Replace this frame's local fog volumes. Omit the call to use only
    /// the atmosphere. Copies into storage reserved when preparing the view.
    pub fn set_fog_volumes(
        &mut self,
        volumes: &[crate::passes::froxel::FogVolume],
    ) -> Result<(), GraphError> {
        if self.scene_scale.is_some() {
            return Err(GraphError::invalid_input(
                "set fog before drawing the main view",
            ));
        }
        self.history
            .as_mut()
            .and_then(|h| h.fog.as_mut())
            .ok_or_else(|| GraphError::invalid_input("froxel programs are not enabled"))?
            .set_volumes(volumes)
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
            .history
            .as_mut()
            .and_then(|h| h.temporal.as_mut())
            .ok_or_else(|| GraphError::invalid_input("missing temporal state"))?;
        history.reactive = Some(mask);
        Ok(())
    }

    /// Supply up to 32 deformed unit spheres in stable order before drawing.
    /// Skin segments use these approximate motion volumes for reprojection.
    /// Cut the camera when reassigning indices. Ignored when no motion pass is active.
    pub fn set_motion_volumes(
        &mut self,
        transforms: &[crate::pbr::Transform],
    ) -> Result<(), GraphError> {
        if !self.film_capture
            && let Some(h) = self.history.as_mut().and_then(|h| h.temporal.as_mut())
        {
            if self.scene_scale.is_some() {
                return Err(GraphError::invalid_input(
                    "set motion volumes before drawing the main view",
                ));
            }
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
    /// Graph that last advanced this camera's temporal or fog history.
    /// None on the first frame, after a cut or without view history. A
    /// rejected recording or film capture never advances this identifier.
    pub fn previous_scene_graph(&self) -> Option<u64> {
        self.history.as_ref().and_then(|h| h.accepted_graph)
    }

    pub fn graph(&mut self) -> &mut Graph {
        self.recording.graph()
    }

    pub(crate) fn meadow_resources(
        &mut self,
    ) -> Result<
        (
            &mut Graph,
            &crate::meadow::Programs,
            &mut crate::meadow::History,
        ),
        GraphError,
    > {
        let programs = self
            .programs
            .meadow
            .as_ref()
            .ok_or_else(|| GraphError::invalid_input("missing meadow programs"))?;
        Ok((self.recording.graph(), programs, self.meadow))
    }

    /// Import the scheduled contents of a persistent buffer at recording time.
    pub fn import_buffer(
        &mut self,
        name: &str,
        key: crate::core::graph::ResourceKey,
    ) -> PipelineResult<crate::core::graph::BufferHandle> {
        self.recording.import_latest_buffer(name, key)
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
        } else {
            self.preserve_film()?;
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

    /// Compose a styled surface after the optional native-resolution scene.
    /// The callback receives the only scene view for this frame. Its commands
    /// must establish the entire linear target (including the background).
    pub fn compose_surface(
        &mut self,
        record: impl FnOnce(
            &mut Graph,
            ImageHandle,
            [u32; 2],
            Option<crate::core::graph::ImageView>,
            &canvas::SurfaceProgram,
        ) -> PipelineResult<()>,
    ) -> PipelineResult<()> {
        if self.linear.is_some() {
            return Err("surface already composed".into());
        }
        let target = self.new_target()?;
        let program = self
            .programs
            .canvas
            .surface()
            .ok_or("styled surface is not prepared")?;
        let g = self.recording.graph();
        let view = self
            .surface_view
            .map(|image| g.image_view(image, 0, 0))
            .transpose()?;
        record(g, target, self.output_extent, view, program)?;
        self.linear = Some(target);
        Ok(())
    }

    // At native resolution the physical film can share the canvas up to
    // the first HUD write. A measurement without overlays needs no copy.
    fn preserve_film(&mut self) -> Result<(), GraphError> {
        if let Some(source) = self.raw_film
            && self.linear == Some(source)
        {
            let [w, h] = self.output_extent;
            let g = self.recording.graph();
            let saved = g.image(output::exposure::FILM, ImageDesc::rgba16_float(w, h))?;
            g.copy_image(TONE_MAP, source, saved)?;
            self.raw_film = Some(saved);
        }
        Ok(())
    }

    /// Draw premultiplied layers at output resolution. A UI-only frame starts clear.
    pub fn draw_overlay(&mut self, layers: &[Layer]) -> Result<(), GraphError> {
        self.preserve_film()?;
        let (target, load) = match self.linear {
            Some(target) => (target, LoadOp::Load),
            None => (self.new_target()?, LoadOp::Clear([0., 0., 0., 1.])),
        };
        self.programs
            .canvas
            .record(self.recording.graph(), target, load, layers)?;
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
    /// Read the temporal motion plane in headless QA. RGBA16F holds the
    /// current-to-previous pixel offset and the previous/current depth.
    #[cfg(feature = "quality-capture")]
    pub fn capture_motion(self) -> PipelineResult<Capture> {
        let image = self
            .velocity
            .ok_or("scene did not record temporal motion")?;
        let extent = self.camera.extent;
        self.submit_capture(image, extent, 8, None)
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
        let captures = std::mem::take(&mut self.captures);
        let (slot, pending) = captures
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.frame.is_none())
            .ok_or("outstanding captures exhaust the prepared frame count")?;
        let report_exposure = exposure.is_some();
        let feedback = if exposure.is_none() && self.update.is_some() {
            self.exposure_readback()?
        } else {
            exposure
        };
        let pixels = self.graph().readback_image(READBACK, image)?;
        let accepted = self.submit()?;
        pending.frame = Some(accepted.id());
        pending.feedback = feedback;
        Ok(Capture {
            report_exposure,
            abandoned: Arc::clone(&pending.abandoned),
            consumed: AtomicBool::new(false),
            slot,
            frame: accepted.id(),
            pixels,
            extent,
            texel_bytes,
        })
    }

    fn submit(self) -> PipelineResult<FrameSubmission> {
        let submission = self.recording.submit()?;
        self.meadow.accept(&submission, !self.film_capture)?;
        if let Some(world) = self.world {
            world.accept(&submission, !self.film_capture)?;
        }
        if let Some(history) = self.history {
            history.accept(&submission)?;
        }
        if let (Some(eye), Some(update)) = (self.eye, self.update) {
            eye.accept(&submission, update)?;
        }
        Ok(submission)
    }
}
