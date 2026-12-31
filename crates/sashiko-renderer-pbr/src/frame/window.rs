//! Standard window rendering. The application owns its event loop.
#[cfg(feature = "quality-capture")]
pub(super) mod quality;
use super::{Frame, FrameDestination, Renderer};
#[cfg(feature = "frame-profiling")]
use crate::core::profiling::trace;
use crate::core::{
    PresentMode, PresentOutcome, PresentationConfig, PresentationMetrics, SubmissionMetrics,
    graph::ImageDesc,
    runtime::{FrameId, Runtime, RuntimeConfig, WindowPresenter, WindowReadiness},
};
use crate::{PipelineResult, pipeline::SceneAssets, view::CameraView};
use raw_window_handle::HasWindowHandle;
use sashiko_renderer::frames::FramesInFlight;
use std::{
    collections::VecDeque,
    num::NonZeroUsize,
    time::{Duration, Instant},
};

/// Graph concurrency and presentation capacity are independent. For example,
/// two Graph slots can overlap a draw and an upload while a single presentation
/// slot limits how far the application can queue display requests.
#[derive(Clone, Copy, Debug)]
pub struct WindowRendererConfig {
    pub frames_in_flight: NonZeroUsize,
    /// Add one execution slot for an independently retired host stream.
    /// Size its graph and resources in the host preparation callback.
    pub transfer_slot: bool,
    pub presentation: PresentationConfig,
    /// Optional initial 3D extent, independent of the window and HUD.
    /// As with [WindowRenderer::set_scene_extent], this overrides render scale.
    pub scene_extent: Option<[u32; 2]>,
    /// Reserve readback capacity with the initial view. A paired plane
    /// also allows single-plane captures. None keeps presentation only.
    #[cfg(feature = "window-capture")]
    pub capture: Option<super::CapturePlane>,
}

impl WindowRendererConfig {
    pub fn new(frames_in_flight: NonZeroUsize) -> Self {
        Self {
            frames_in_flight,
            transfer_slot: false,
            presentation: PresentationConfig::default(),
            scene_extent: None,
            #[cfg(feature = "window-capture")]
            capture: None,
        }
    }
}

pub struct WindowRenderer {
    transfer_pool: Option<crate::core::graph::GraphPool>,
    presenter: WindowPresenter,
    renderer: Renderer,
    accepted: FramesInFlight<Option<super::ExposureReadback>>,
    profile: Option<VecDeque<SubmissionMetrics>>,
    timing_presentation: bool,
    defer_for_asset_change: bool,
    #[cfg(feature = "window-capture")]
    capture: Option<CaptureBuffer>,
}

#[cfg(feature = "window-capture")]
struct CaptureBuffer {
    plane: super::CapturePlane,
    display: crate::core::ImageFormat,
    exposure: Option<super::DisplayExposure>,
    bytes: Vec<u8>,
    depth: Option<Vec<u8>>,
    depth_ready: Option<([u32; 2], usize)>,
    pending: Option<PendingCapture>,
    #[cfg(feature = "quality-capture")]
    quality: Option<Box<quality::Buffers>>,
    ready: Option<(u64, [u32; 2], usize)>,
}

#[cfg(feature = "window-capture")]
struct PendingCapture {
    #[cfg(feature = "quality-capture")]
    quality: Option<quality::Pending>,
    frame: FrameId,
    pixels: crate::core::graph::PassHandle,
    tag: u64,
    size: [u32; 2],
    depth: Option<(crate::core::graph::PassHandle, [u32; 2])>,
}

#[cfg(feature = "window-capture")]
impl super::CapturePlane {
    fn paired(self) -> bool {
        !matches!(self, Self::DisplayColor | Self::SceneDepth)
    }

    fn check_samples(self, samples: crate::core::graph::SampleCount) -> PipelineResult<()> {
        if self != Self::DisplayColor && samples != crate::core::graph::SampleCount::X1 {
            return Err("multisampled view has no single-sample scene depth".into());
        }
        Ok(())
    }
}

#[cfg(feature = "window-capture")]
impl super::WindowCapture<'_> {
    /// Encode display-linear RGB once, discarding alpha. The caller owns
    /// exactly three bytes per pixel, in the same row order as the capture.
    pub fn copy_srgb8(&self, rgb: &mut [u8]) -> PipelineResult<()> {
        use crate::core::ImageFormat;
        fn encode(x: f32) -> u8 {
            let y = if x <= 0.0031308 {
                x * 12.92
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            (255. * y).round() as u8
        }
        let [w, h] = self.extent;
        let (dst, tail) = rgb.as_chunks_mut::<3>();
        if !tail.is_empty()
            || dst.len() as u64 != u64::from(w) * u64::from(h)
            || self.format.packed_byte_len(w, h) != Some(self.bytes.len() as u64)
        {
            return Err("RGB conversion size differs from the window capture".into());
        }
        match self.format {
            ImageFormat::Rgba16Float => {
                for (out, pixel) in dst.iter_mut().zip(self.bytes.as_chunks::<8>().0) {
                    for (channel, bytes) in out.iter_mut().zip(pixel.as_chunks::<2>().0) {
                        *channel = encode(half::f16::from_le_bytes(*bytes).to_f32());
                    }
                }
            }
            ImageFormat::Rgba8Unorm => {
                let table = std::array::from_fn::<_, 256, _>(|i| encode(i as f32 / 255.));
                for (out, &[r, g, b, _]) in dst.iter_mut().zip(self.bytes.as_chunks::<4>().0) {
                    *out = [r, g, b].map(|c| table[c as usize]);
                }
            }
            _ => return Err("sRGB conversion requires a linear color plane".into()),
        }
        Ok(())
    }
}

#[cfg(feature = "window-capture")]
impl CaptureBuffer {
    fn new(
        paired: bool,
        extent: [u32; 2],
        scene: Option<[u32; 2]>,
        display: crate::core::ImageFormat,
    ) -> PipelineResult<Self> {
        let mut buffer = Self {
            plane: super::CapturePlane::DisplayColor,
            display,
            exposure: None,
            bytes: Vec::new(),
            depth: paired.then(Vec::new),
            depth_ready: None,
            pending: None,
            #[cfg(feature = "quality-capture")]
            quality: None,
            ready: None,
        };
        buffer.reserve(extent)?;
        if let Some(extent) = scene {
            buffer.reserve(extent)?;
        }
        Ok(buffer)
    }

    fn reserve(&mut self, extent: [u32; 2]) -> PipelineResult<()> {
        #[cfg(feature = "quality-capture")]
        if let Some(qa) = &mut self.quality {
            qa.reserve(extent)?;
        }
        let reserve_plane =
            |buf: &mut Vec<u8>, format: crate::core::ImageFormat| -> PipelineResult<()> {
                let size = usize::try_from(
                    format
                        .packed_byte_len(extent[0], extent[1])
                        .ok_or("window capture dimensions overflow")?,
                )?;
                if size > buf.len() {
                    buf.try_reserve_exact(size - buf.len())?;
                    buf.resize(size, 0);
                }
                Ok(())
            };
        reserve_plane(&mut self.bytes, self.display)?;
        if let Some(depth) = &mut self.depth {
            reserve_plane(depth, crate::core::ImageFormat::Depth32Float)?;
        }
        Ok(())
    }
}

impl crate::pipeline::AssetTarget for WindowRenderer {
    type Device = Runtime;
    fn asset_renderer(&mut self) -> &mut crate::pipeline::SceneRenderer {
        &mut self.renderer.drawing
    }
    fn poll_draws_before_asset_transfer(&mut self) -> PipelineResult<()> {
        // Presentation can pin Graph storage after a draw result has been
        // consumed. Let transfers see returned leases before the next draw
        // immediately takes them again, even with a stationary camera.
        #[cfg(feature = "frame-profiling")]
        let poll = trace::zone("asset_poll");
        self.presenter.poll()?;
        self.retire_graph(Duration::ZERO)?;
        #[cfg(feature = "frame-profiling")]
        drop(poll);
        let (_, pool, runtime) = self.renderer.drawing.parts_mut();
        if pool.leased_slots() >= self.accepted.limit()
            || (!self.accepted.is_empty() && runtime.pending_frames() >= self.accepted.limit())
        {
            self.defer_for_asset_change = true;
        }
        Ok(())
    }
    fn poll_presentation_for_asset_change(&mut self) -> PipelineResult<bool> {
        let ready = self.wait_idle(Duration::ZERO)?;
        self.defer_for_asset_change = !ready;
        Ok(ready)
    }
}

impl WindowRenderer {
    /// Configure the same worker policy used by the headless scene renderer.
    pub fn prepare_jobs(
        &mut self,
        jobs: impl Into<crate::core::jobs::SharedJobs>,
    ) -> PipelineResult<()> {
        self.renderer.prepare_jobs(jobs)
    }

    /// Configure CPU scene jobs independently of Graph and native recording.
    pub fn prepare_scene_jobs(
        &mut self,
        jobs: impl Into<crate::core::jobs::SharedJobs>,
        min_objects: NonZeroUsize,
    ) -> PipelineResult<()> {
        self.renderer.prepare_scene_jobs(jobs, min_objects)
    }
    pub fn new(
        window: impl HasWindowHandle + 'static,
        backend: RuntimeConfig,
        camera: CameraView,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<Self> {
        Self::new_with(window, backend, camera, assets, NonZeroUsize::MIN, |_| {
            Ok(())
        })
    }

    /// Prepare application passes and capacity for overlapping frame and asset submissions.
    pub fn new_with(
        window: impl HasWindowHandle + 'static,
        backend: RuntimeConfig,
        camera: CameraView,
        assets: SceneAssets<'_>,
        frames_in_flight: NonZeroUsize,
        configure: impl FnOnce(
            &mut crate::core::capacity::Preparation,
        ) -> Result<(), crate::core::graph::GraphError>,
    ) -> PipelineResult<Self> {
        Self::new_configured(
            window,
            backend,
            camera,
            crate::pipeline::StandardConfig::new(camera.extent),
            assets,
            WindowRendererConfig::new(frames_in_flight),
            configure,
        )
    }

    /// Reserve display sources and native presentation slots from the same
    /// settings. Resizing or preparing capture keeps these reservations.
    pub fn new_configured(
        window: impl HasWindowHandle + 'static,
        mut backend: RuntimeConfig,
        camera: CameraView,
        config: crate::pipeline::StandardConfig,
        mut assets: SceneAssets<'_>,
        window_config: WindowRendererConfig,
        configure: impl FnOnce(
            &mut crate::core::capacity::Preparation,
        ) -> Result<(), crate::core::graph::GraphError>,
    ) -> PipelineResult<Self> {
        let agx_lut = assets.agx_lut;
        let mut config = config;
        #[cfg(feature = "quality-capture")]
        if window_config.capture == Some(super::CapturePlane::Quality) {
            let programs = &mut assets.frame_programs;
            // The diagnostic MRT appends to the two opaque AO surfaces.
            // Froxel fog is composited later and only changes BLEND variants.
            if programs
                .post
                .as_ref()
                .is_none_or(|p| p.surface_count() != 2)
            {
                return Err("quality capture requires two post surfaces".into());
            }
            let format = programs
                .pbr
                .as_mut()
                .unwrap_or(&mut config.shader_assets)
                .capture_format()?;
            programs
                .temporal
                .as_mut()
                .ok_or("quality capture requires temporal reconstruction")?
                .enable_capture(format)?;
        }
        let mut frame_programs = std::mem::take(&mut assets.frame_programs);
        config.display.get_or_insert_with(Default::default);
        let WindowRendererConfig {
            frames_in_flight,
            transfer_slot,
            presentation,
            scene_extent,
            #[cfg(feature = "window-capture")]
            capture,
        } = window_config;
        let destination = FrameDestination::Window(presentation);
        #[cfg(feature = "window-capture")]
        let destination = if let Some(plane) = capture {
            plane.check_samples(config.samples)?;
            FrameDestination::CaptureWindow(presentation, plane.paired())
        } else {
            destination
        };
        let mut plan = Renderer::prepare(
            camera,
            &mut config,
            scene_extent,
            assets,
            destination.clone(),
            frames_in_flight,
            &mut frame_programs,
        )?;
        let host = Renderer::prepare_host(&mut plan, configure)?;
        plan.fit_backend(&mut backend)?;
        #[cfg(feature = "window-capture")]
        let capture = capture
            .map(|plane| -> PipelineResult<CaptureBuffer> {
                let buffer = CaptureBuffer::new(
                    plane.paired(),
                    camera.extent,
                    scene_extent,
                    frame_programs.output()?.options().format(),
                )?;
                #[cfg(feature = "quality-capture")]
                if plane == super::CapturePlane::Quality {
                    let mut buffer = buffer;
                    let mut qa = Box::new(quality::Buffers::new(
                        quality::ShadowCapture::from_config(&config.shadows)?,
                    ));
                    qa.reserve(camera.extent)?;
                    if config.two_pass_occlusion {
                        qa.reserve_visibility(plan.scene_limits().max_draws)?;
                    }
                    if let Some(s) = scene_extent {
                        qa.reserve(s)?
                    }
                    buffer.quality = Some(qa);
                    return Ok(buffer);
                }
                Ok(buffer)
            })
            .transpose()?;
        let mut limits = plan.owned_runtime_limits()?;
        let transfer_pool = if transfer_slot {
            // A separate Graph lease and execution slot let transfers
            // overlap fully queued draws without a third set of raster
            // targets. The host's working set is already in the plan.
            limits.frames = limits
                .frames
                .checked_add(1)
                .ok_or("too many window slots")?;
            limits.results = limits.results.max(limits.frames);
            Some(crate::core::graph::GraphPool::new(
                host.replacement_limits(Default::default())?.graph,
                1,
            )?)
        } else {
            None
        };
        let (runtime, presenter) = Runtime::for_window(
            backend,
            limits,
            plan.preparation().working_set(),
            window,
            presentation,
        )?;
        let working_set = Renderer::base_working_set(&plan)?;
        let mut drawing = plan.begin_with_runtime(runtime)?.wait()?;
        let eye = frame_programs.create_eye(&mut drawing, config.display, agx_lut)?;
        Ok(Self {
            transfer_pool,
            presenter,
            renderer: Renderer {
                config,
                world: frame_programs
                    .world
                    .as_ref()
                    .map(|_| crate::world::State::new())
                    .transpose()?,
                meadow: Default::default(),
                history: frame_programs.history(camera.extent)?,
                programs: frame_programs,
                drawing,
                eye,
                capture_metrics: None,
                capture_exposure: None,
                captures: Default::default(),
                camera,
                scene_extent,
                working_set,
                destination,
                host,
                scene_passes: None,
            },
            accepted: FramesInFlight::new(frames_in_flight)?,
            profile: None,
            timing_presentation: false,
            defer_for_asset_change: false,
            #[cfg(feature = "window-capture")]
            capture,
        })
    }

    /// Read runtime limits and on-demand backend telemetry at observation boundaries.
    pub fn runtime_info(&mut self) -> &Runtime {
        self.renderer.drawing.runtime()
    }

    /// Add one-time upload destinations before loading the scene. Reserve
    /// upload capacity in the host callback. Register the images before
    /// the next working-set change, which drops these temporary classes.
    pub fn prepare_initial_images(
        &mut self,
        images: impl IntoIterator<Item = ImageDesc>,
    ) -> PipelineResult<()> {
        self.ready_for_change()?;
        self.renderer.drawing.prepare_initial_images(images)
    }

    /// Share the prepared pool with a bounded, independently retired asset
    /// stream. Poll draws first so a busy presenter cannot starve the stream.
    /// The stream must leave capacity for a draw and collect its own receipts.
    pub fn transfer_queue(&mut self) -> PipelineResult<crate::pipeline::TransferQueue<'_>> {
        self.presenter.poll()?;
        self.retire_graph(Duration::ZERO)?;
        let (_, pool, runtime) = self.renderer.drawing.parts_mut();
        Ok(crate::pipeline::TransferQueue::new(
            runtime,
            self.transfer_pool.as_mut().unwrap_or(pool),
        ))
    }

    /// Check and register the new resident revisions of streamed meshes
    /// for the current view. Call after the final accepted upload, before
    /// the first draw of the replacement. Uses the existing scene limits
    /// and pipelines, without waiting for the previous version's frames.
    pub fn register_streamed_pairs(
        &mut self,
        changed: crate::pipeline::SceneInput<'_>,
    ) -> PipelineResult<()> {
        let view = self.renderer.camera.id;
        let (driver, _, _) = self.renderer.drawing.parts_mut();
        let id = driver.pipeline_for_view(view)?;
        driver.prepare_scene(id, changed)?;
        Ok(())
    }

    /// Retire a static ray scene and its persistent buffers at an idle scene
    /// boundary. Keep ownership on a busy renderer so the caller can retry.
    #[cfg(all(feature = "vulkan", feature = "d3d12"))]
    pub fn retire_probes(
        &mut self,
        probes: &mut Option<crate::ddgi::WindowProbes>,
    ) -> PipelineResult<()> {
        self.ready_for_change()?;
        if let Some(p) = probes.take() {
            p.release(self.renderer.drawing.runtime())?;
        }
        Ok(())
    }

    /// Add a texture reservation at an explicit capacity-change boundary.
    pub fn prepare_texture(
        &mut self,
        name: &str,
        desc: ImageDesc,
        simultaneous: usize,
    ) -> PipelineResult<()> {
        self.renderer.prepare_texture(name, desc, simultaneous)
    }

    /// Upload the static surface pages and the corresponding dynamic probe volume.
    pub fn load_surface_lighting(
        &mut self,
        surfaces: &crate::pbr::SurfaceLightmaps,
        reflections: Option<&crate::pbr::ReflectionProbes>,
    ) -> PipelineResult<crate::pipeline::ResidentBakedLighting> {
        self.ready_for_change()?;
        self.renderer.load_surface_lighting(surfaces, reflections)
    }

    /// Prepare baked diffuse and specular lighting on this renderer's device.
    pub fn load_probe_lighting(
        &mut self,
        assets: crate::pipeline::ProbeLighting<'_>,
    ) -> PipelineResult<crate::pipeline::ResidentBakedLighting> {
        self.ready_for_change()?;
        self.renderer.load_probe_lighting(assets)
    }

    #[cfg(feature = "quality-capture")]
    fn reserve_visibility(&mut self, assets: &SceneAssets<'_>) -> PipelineResult<()> {
        if self.renderer.config.two_pass_occlusion
            && let Some(qa) = self.capture.as_mut().and_then(|c| c.quality.as_mut())
        {
            let draws = assets
                .instance_count(assets.draws)?
                .checked_add(Renderer::additional_objects(assets))
                .ok_or("QA draw capacity overflow")?;
            qa.reserve_visibility(draws)?;
        }
        Ok(())
    }

    /// Prepare the active geometry, materials and local lights at a scene change.
    pub fn prepare_scene(
        &mut self,
        assets: SceneAssets<'_>,
    ) -> Result<(), crate::AssetPrepareError> {
        self.ready_for_change()
            .map_err(crate::AssetPrepareError::from)?;
        #[cfg(feature = "quality-capture")]
        self.reserve_visibility(&assets)
            .map_err(crate::AssetPrepareError::from)?;
        self.renderer.prepare_scene(assets)
    }

    /// Replace the scene-specific passes, for example after building a new
    /// ray scene. Supply the complete set, or an empty closure to clear it.
    /// Window reservations and texture capacity are separate. Both persist
    /// across resizes.
    pub fn prepare_scene_with_passes(
        &mut self,
        assets: SceneAssets<'_>,
        configure: impl FnOnce(
            &mut crate::core::capacity::Preparation,
        ) -> Result<(), crate::core::graph::GraphError>,
    ) -> PipelineResult<()> {
        self.ready_for_change()?;
        #[cfg(feature = "quality-capture")]
        self.reserve_visibility(&assets)?;
        self.renderer.replace_scene_passes(assets, configure)
    }

    /// Initialize a registered host buffer at a scene boundary. Reserve its
    /// physical class and the largest single upload before calling. The caller
    /// deletes the key on the returned runtime after the last use.
    pub fn upload_buffer(
        &mut self,
        name: &str,
        bytes: &[u8],
    ) -> PipelineResult<crate::core::graph::ResourceKey> {
        use crate::core::graph::{BufferDesc, GraphCapacity, GraphPool};
        self.ready_for_change()?;
        let rt = self.renderer.drawing.runtime();
        // Index provenance can retain the upload Graph for the buffer's
        // lifetime. Never take a frame or streaming slot for this transfer.
        let mut pool = GraphPool::new(
            GraphCapacity {
                upload_bytes: bytes.len(),
                ..Default::default()
            },
            1,
        )?;
        let mut graph = pool.begin()?;
        let key = rt.register_buffer(
            name,
            BufferDesc {
                size: bytes.len() as u64,
            },
        )?;
        let upload = (|| -> PipelineResult<()> {
            let handle = graph.import_buffer(name, &rt.refresh_buffer(key)?)?;
            graph.upload_buffer(name, handle, 0, bytes)?;
            graph.export_buffer(handle)?;
            let submitted = rt.submit(&graph.compile()?)?;
            while rt
                .wait_for_frame(submitted.id(), Duration::from_secs(1))?
                .is_none()
            {}
            Ok(())
        })();
        if let Err(error) = upload {
            rt.delete(key)?;
            return Err(error);
        }
        Ok(key)
    }

    #[cfg(all(feature = "vulkan", feature = "d3d12"))]
    pub(crate) fn discard_uploads(
        &mut self,
        keys: impl IntoIterator<Item = crate::core::graph::ResourceKey>,
    ) -> PipelineResult<()> {
        self.ready_for_change()?;
        Self::release_buffers(self.renderer.drawing.runtime(), keys)
    }

    #[cfg(all(feature = "vulkan", feature = "d3d12"))]
    pub(crate) fn release_buffers(
        rt: &mut Runtime,
        keys: impl IntoIterator<Item = crate::core::graph::ResourceKey>,
    ) -> PipelineResult<()> {
        let mut first = None;
        for key in keys {
            if let Err(error) = rt.delete(key) {
                first.get_or_insert(error);
            }
        }
        if let Some(error) = first {
            return Err(error.into());
        }
        Ok(())
    }

    /// Current internal raster resolution, including an exact override.
    pub fn render_extent(&self) -> [u32; 2] {
        self.renderer.render_extent()
    }
    /// Change to a prepared scale between frames, keeping the same window
    /// and the display-resolution temporal history.
    pub fn set_render_scale(&mut self, scale: crate::RenderScale) -> PipelineResult<()> {
        self.renderer.set_render_scale(scale)
    }
    /// Set the 3D resolution independently of the window and its HUD.
    pub fn set_scene_extent(
        &mut self,
        extent: Option<[u32; 2]>,
        assets: SceneAssets<'_>,
    ) -> PipelineResult<()> {
        self.ready_for_change()?;
        #[cfg(feature = "quality-capture")]
        self.reserve_visibility(&assets)?;
        #[cfg(feature = "window-capture")]
        if let (Some(buffer), Some(size)) = (&mut self.capture, extent) {
            buffer.reserve(size)?;
        }
        self.renderer.set_scene_extent(extent, assets)
    }

    fn ready_for_change(&mut self) -> PipelineResult<()> {
        if self.presenter.has_pending_frame() {
            use crate::core::capacity::{
                CapacityRecovery, RuntimeCapacityError, RuntimeCapacityKind,
            };
            return Err(RuntimeCapacityError::new(
                RuntimeCapacityKind::PresentationSlots,
                CapacityRecovery::Poll,
                Some(1),
                Some(2),
            )
            .into());
        }
        self.wait_for_change()
    }

    fn wait_for_change(&mut self) -> PipelineResult<()> {
        while !self.wait_idle(Duration::from_secs(1))? {}
        self.renderer.drawing.drain_asset_transfers()
    }

    /// Allocate a collector for the standard frame recipe at its current
    /// scene capacity. Each visible material group can add a separate GPU
    /// interval. Custom passes may need their own larger collector.
    pub fn create_pass_profiler(
        &self,
        samples: usize,
    ) -> PipelineResult<crate::core::profiling::PassProfiler> {
        self.create_pass_profiler_with_split(samples, None)
    }

    /// As [Self::create_pass_profiler], with an optional extra marker after
    /// the leading barriers of the first matching Vulkan pass.
    pub fn create_pass_profiler_with_split(
        &self,
        samples: usize,
        vulkan_pass: Option<&str>,
    ) -> PipelineResult<crate::core::profiling::PassProfiler> {
        use crate::passes::pbr::visibility;
        let (mut passes, mut names) = (128, 4096);
        #[cfg(feature = "vfx")]
        if let Some(vfx) = &self.renderer.programs.vfx {
            let extra = vfx.profile_passes();
            passes += extra;
            names += extra * 32;
        }
        if self.renderer.programs.water.is_some() {
            let extra = crate::passes::water::PROFILE_PASSES;
            passes += extra;
            names += extra * 32;
        }
        if self.renderer.config.technique == crate::techniques::Technique::VisibilityBuffer {
            // Preparation caps the address space at 22 bits. Include the
            // procedural cover group and the fixed coverage/list/resolve passes.
            let groups = self.renderer.drawing.limits.visibility_groups() + 1;
            passes += groups + 8;
            names += groups * visibility::SHADE.len() + 256;
        }
        Ok(crate::core::profiling::PassProfiler::with_split(
            samples,
            passes.try_into()?,
            names,
            vulkan_pass,
        ))
    }

    /// Collect pass detail for frame draws, excluding auxiliary uploads.
    /// Configure at an idle boundary. This is independent of the
    /// graph timing switch, so it can be prepared before enabling profiling.
    pub fn set_pass_profiler(
        &mut self,
        collector: Option<crate::core::profiling::PassProfiler>,
    ) -> PipelineResult<()> {
        self.ready_for_change()?;
        self.renderer
            .drawing
            .runtime()
            .set_pass_profiler(collector.map(|c| c.frame_images_only()))?;
        Ok(())
    }

    /// Current graph and presentation timestamp switches, respectively.
    #[cfg(feature = "frame-profiling")]
    pub fn timing_enabled(&self) -> (bool, bool) {
        (self.profile.is_some(), self.timing_presentation)
    }

    /// Configure timestamps at an idle change boundary. The graph and the
    /// fullscreen presentation commands have separate GPU intervals.
    pub fn set_profiling(&mut self, enabled: bool) -> PipelineResult<()> {
        self.configure_timing(enabled, enabled)
    }

    /// Enable timing of scene graphs independently of the presenter.
    /// Dynamic resolution can consume retired intervals without competing
    /// with pending presents for the presenter's bounded query slots.
    pub fn set_graph_profiling(&mut self, enabled: bool) -> PipelineResult<()> {
        self.configure_timing(enabled, self.timing_presentation)
    }

    fn configure_timing(&mut self, graph: bool, presentation: bool) -> PipelineResult<()> {
        let old = self.profile.is_some();
        if old == graph && self.timing_presentation == presentation {
            return Ok(());
        }
        self.ready_for_change()?;
        if old != graph {
            self.renderer.drawing.runtime().set_profiling(graph)?;
        }
        if self.timing_presentation != presentation
            && let Err(error) = self.presenter.set_profiling(presentation)
        {
            if old != graph {
                self.renderer.drawing.runtime().set_profiling(old)?;
            }
            return Err(error.into());
        }
        if old != graph {
            self.profile = graph.then(|| VecDeque::with_capacity(self.accepted.limit()));
        }
        self.timing_presentation = presentation;
        Ok(())
    }

    /// Take the oldest retained graph sample. The queue retains up to the
    /// configured frame count. Drain after draws and after the final idle wait.
    pub fn take_graph_profile(&mut self) -> Option<SubmissionMetrics> {
        self.profile.as_mut()?.pop_front()
    }

    /// Drain completed presentation samples after draw attempts and idle waits.
    pub fn take_presentation_profile(&mut self) -> Option<PresentationMetrics> {
        self.presenter.take_profile()
    }

    /// Optionally wait for the previous presentation after graph submission.
    /// On timeout the next draw retries the pending image without rebuilding it.
    pub fn set_frame_pacing(&mut self, budget: Option<Duration>) {
        self.presenter.set_frame_pacing(budget);
    }

    /// Requested mode, including a change pending preparation.
    pub fn present_mode(&self) -> Option<PresentMode> {
        self.presenter.present_mode()
    }

    /// Apply a supported presentation mode at a change boundary.
    pub fn set_present_mode(&mut self, mode: PresentMode) -> PipelineResult<()> {
        self.ready_for_change()?;
        self.presenter.set_present_mode(mode)?;
        Ok(())
    }

    /// Uncollected scene draws in submission order. After removing an asset
    /// from future draws, retain its logical charge until the last ID seen
    /// here leaves this renderer's FIFO. New draws do not extend that wait.
    /// This snapshot does not poll, and covers neither transfers nor presentation.
    pub fn pending_draws(&self) -> impl DoubleEndedIterator<Item = FrameId> + '_ {
        self.accepted.pending()
    }

    fn retire_graph(&mut self, timeout: Duration) -> PipelineResult<bool> {
        let start = (!timeout.is_zero()).then(Instant::now);
        while let Some((mut result, feedback)) = self.accepted.wait_next(
            self.renderer.drawing.runtime(),
            start.map_or(Duration::ZERO, |t| timeout.saturating_sub(t.elapsed())),
        )? {
            if let Some(samples) = &mut self.profile
                && let Some(sample) = result.metrics().copied()
            {
                #[cfg(feature = "frame-profiling")]
                trace::retired(result.id(), sample);
                if samples.len() == self.accepted.limit() {
                    samples.pop_front();
                }
                samples.push_back(sample);
            }
            let _measured = super::resolve_feedback(&mut self.renderer.eye, feedback, &mut result)?;
            #[cfg(feature = "window-capture")]
            if let Some(buffer) = &mut self.capture
                && buffer
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.frame == result.id())
                && let Some(pending) = buffer.pending.take()
            {
                let size = result.readback_len(pending.pixels)?;
                let out = buffer
                    .bytes
                    .get_mut(..size)
                    .ok_or("window capture exceeded preparation")?;
                buffer.exposure =
                    _measured.filter(|_| buffer.plane != super::CapturePlane::SceneDepth);
                result.readback_into(pending.pixels, out)?;
                if let Some((depth, extent)) = pending.depth {
                    let len = result.readback_len(depth)?;
                    let out = buffer
                        .depth
                        .as_mut()
                        .and_then(|b| b.get_mut(..len))
                        .ok_or("window depth exceeded preparation")?;
                    result.readback_into(depth, out)?;
                    buffer.depth_ready = Some((extent, len));
                }
                #[cfg(feature = "quality-capture")]
                if let Some(quality) = pending.quality {
                    buffer
                        .quality
                        .as_mut()
                        .ok_or("quality slot absent")?
                        .retire(quality, &mut result)?;
                }
                buffer.ready = Some((pending.tag, pending.size, size));
            }
        }
        Ok(self.accepted.is_empty())
    }

    /// Retire the last render result and the presenter's source leases within
    /// one timeout. A queued but unpresented image still needs a draw retry.
    pub fn wait_idle(&mut self, timeout: Duration) -> PipelineResult<bool> {
        if self.presenter.has_pending_frame() {
            return Ok(false);
        }
        let start = Instant::now();
        if !self.retire_graph(timeout)? {
            return Ok(false);
        }
        Ok(self
            .presenter
            .wait_idle(timeout.saturating_sub(start.elapsed()))?)
    }

    pub fn set_exposure_mode(
        &mut self,
        mode: crate::passes::output::ExposureMode,
    ) -> Result<(), crate::core::graph::GraphError> {
        self.renderer.set_exposure_mode(mode)
    }
    /// Last completed metering result, excluding camera compensation.
    /// No GPU wait. There is no automatic result before the first retirement.
    pub fn adapted_ev(&self) -> Option<f32> {
        self.renderer.eye.as_ref().and_then(|eye| eye.adapted_ev())
    }
    pub fn lock_exposure(&mut self, locked: bool) {
        self.renderer.lock_exposure(locked)
    }
    pub fn set_exposure_compensation(
        &mut self,
        ev: f32,
    ) -> Result<(), crate::core::graph::GraphError> {
        self.renderer.set_exposure_compensation(ev)
    }
    pub fn set_camera(&mut self, camera: crate::pbr::ViewInput) {
        self.renderer.set_camera(camera);
    }
    pub fn cut_camera(&mut self, camera: crate::pbr::ViewInput) -> PipelineResult<()> {
        self.renderer.cut_camera(camera)
    }

    /// Apply a window size event at a change boundary. Zero size suspends presentation.
    pub fn resize(&mut self, extent: [u32; 2], assets: SceneAssets<'_>) -> PipelineResult<()> {
        self.presenter.discard_frame();
        if !extent.contains(&0) && self.renderer.camera.extent != extent {
            self.wait_for_change()?;
            #[cfg(feature = "quality-capture")]
            self.reserve_visibility(&assets)?;
            let camera = CameraView {
                extent,
                ..self.renderer.camera
            };
            #[cfg(feature = "window-capture")]
            if let Some(buffer) = &mut self.capture {
                buffer.reserve(extent)?;
            }
            let changed = self.renderer.reconfigure(camera, assets);
            if self.renderer.camera.extent == extent {
                self.presenter.resize(extent[0], extent[1]);
            }
            return changed;
        }
        self.presenter.resize(extent[0], extent[1]);
        Ok(())
    }

    /// Close presentation and return the device for releasing host-owned assets.
    pub fn into_runtime(mut self) -> PipelineResult<Runtime> {
        while !self.presenter.close(Duration::from_secs(1))? {}
        while !self.retire_graph(Duration::from_secs(1))? {}
        self.renderer.into_runtime()
    }

    /// A pending present retries the accepted image. It does not resubmit the scene.
    pub fn draw(
        &mut self,
        draw: impl FnOnce(&mut Frame<'_>) -> PipelineResult<()>,
    ) -> PipelineResult<PresentOutcome> {
        self.draw_with_pacing(draw, || {})
    }

    /// Give the application a pacing point after the scene is queued,
    /// before its first presentation attempt. Neither callback runs
    /// again on a pending-image retry. The renderer supplies no delay.
    pub fn draw_with_pacing(
        &mut self,
        draw: impl FnOnce(&mut Frame<'_>) -> PipelineResult<()>,
        before_present: impl FnOnce(),
    ) -> PipelineResult<PresentOutcome> {
        self.draw_inner(
            #[cfg(feature = "window-capture")]
            None,
            draw,
            before_present,
        )
    }

    /// Prepare one capture slot at an explicit idle/change boundary. Only
    /// paired captures need a second concurrent D32 readback reservation.
    /// Set [WindowRendererConfig::capture] for known startup requirements to
    /// avoid rebuilding the scene just to enable readback.
    #[cfg(feature = "window-capture")]
    pub fn prepare_capture(&mut self, assets: SceneAssets<'_>, paired: bool) -> PipelineResult<()> {
        if paired {
            super::CapturePlane::DisplayAndDepth.check_samples(self.renderer.config.samples)?;
        }
        if let Some(buffer) = &self.capture {
            if paired && buffer.depth.is_none() {
                return Err("prepare paired capture at the initial change boundary".into());
            }
            return Ok(());
        }
        self.ready_for_change()?;
        let buffer = CaptureBuffer::new(
            paired,
            self.renderer.camera.extent,
            self.renderer.scene_extent,
            self.renderer.programs.output()?.options().format(),
        )?;
        let FrameDestination::Window(config) = self.renderer.destination else {
            return Err("expected a window presentation target".into());
        };
        self.renderer.destination = FrameDestination::CaptureWindow(config, paired);
        if let Err(err) = self.renderer.reconfigure(self.renderer.camera, assets) {
            self.renderer.destination = FrameDestination::Window(config);
            return Err(err);
        }
        self.capture = Some(buffer);
        Ok(())
    }

    /// Returns false until the prior result has been consumed or before preparation.
    #[cfg(feature = "window-capture")]
    pub fn capture_available(&self) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|b| b.pending.is_none() && b.ready.is_none())
    }

    /// Capture this draw if the draw callback runs. Presentation retries retain
    /// the original tag and image. Call draw normally when the slot is occupied.
    #[cfg(feature = "window-capture")]
    pub fn draw_with_capture(
        &mut self,
        tag: u64,
        plane: super::CapturePlane,
        draw: impl FnOnce(&mut Frame<'_>) -> PipelineResult<()>,
    ) -> PipelineResult<PresentOutcome> {
        if !self.capture_available() {
            return Err("window capture slot unavailable".into());
        }
        if plane.paired() && self.capture.as_ref().is_none_or(|b| b.depth.is_none()) {
            return Err("paired capture was not prepared".into());
        }
        #[cfg(feature = "quality-capture")]
        if plane == super::CapturePlane::Quality
            && self.capture.as_ref().is_none_or(|b| b.quality.is_none())
        {
            return Err("quality capture was not prepared".into());
        }
        plane.check_samples(self.renderer.config.samples)?;
        self.draw_inner(Some((tag, plane)), draw, || {})
    }

    /// Poll once and borrow tightly packed top-down texels. Display color is
    /// linear RGBA8 or RGBA16F according to the prepared SDR program.
    /// SceneColorAndDepth captures only the native scene color.
    /// Scene depth is D32 before compositing.
    #[cfg(feature = "window-capture")]
    pub fn take_capture(&mut self) -> PipelineResult<Option<super::WindowCapture<'_>>> {
        self.retire_graph(Duration::ZERO)?;
        Ok(self.capture.as_mut().and_then(|buffer| {
            let (tag, extent, size) = buffer.ready.take()?;
            Some(super::WindowCapture {
                tag,
                extent,
                plane: buffer.plane,
                format: match buffer.plane {
                    super::CapturePlane::SceneDepth => crate::core::ImageFormat::Depth32Float,
                    super::CapturePlane::SceneColorAndDepth => crate::core::ImageFormat::Rgba8Unorm,
                    _ => buffer.display,
                },
                #[cfg(feature = "quality-capture")]
                quality: buffer.quality.as_mut().and_then(|q| q.take()),
                exposure: buffer.exposure,
                bytes: &buffer.bytes[..size],
                scene_depth: buffer.depth_ready.take().map(|(extent, n)| {
                    (
                        extent,
                        &buffer.depth.as_ref().expect("paired capture prepared")[..n],
                    )
                }),
            })
        }))
    }

    fn draw_inner(
        &mut self,
        #[cfg(feature = "window-capture")] tag: Option<(u64, super::CapturePlane)>,
        draw: impl FnOnce(&mut Frame<'_>) -> PipelineResult<()>,
        before_present: impl FnOnce(),
    ) -> PipelineResult<PresentOutcome> {
        #[cfg(feature = "frame-profiling")]
        let poll = trace::zone("poll");
        self.presenter.poll()?;
        self.retire_graph(Duration::ZERO)?;
        #[cfg(feature = "frame-profiling")]
        drop(poll);
        if self.presenter.has_pending_frame() {
            return self.present_pending();
        }
        // Leave one opportunity to change the working set after the presented
        // frame retires. A canceled request cannot suppress a subsequent draw.
        if std::mem::take(&mut self.defer_for_asset_change) {
            #[cfg(feature = "frame-profiling")]
            trace::count("retry.assets", 1);
            return Ok(PresentOutcome::NotReady);
        }
        // Asset transfers share the native execution slots with window frames.
        let limit = self.accepted.limit() + usize::from(self.transfer_pool.is_some());
        let Some(slot) = self
            .accepted
            .try_reserve()
            .filter(|_| self.renderer.drawing.runtime().pending_frames() < limit)
        else {
            #[cfg(feature = "frame-profiling")]
            trace::count("retry.graph_slot", 1);
            return Ok(PresentOutcome::NotReady);
        };
        match self.presenter.prepare()? {
            WindowReadiness::Pending => {
                #[cfg(feature = "frame-profiling")]
                trace::count("retry.window", 1);
                return Ok(PresentOutcome::NotReady);
            }
            WindowReadiness::Suspended => return Ok(PresentOutcome::Suspended),
            WindowReadiness::Ready { extent, .. }
                if [extent.0, extent.1] != self.renderer.camera.extent =>
            {
                return Ok(PresentOutcome::RecreateRequired);
            }
            WindowReadiness::Ready { .. } => {}
        }
        let (mut receipt, feedback) = {
            #[cfg(feature = "frame-profiling")]
            let build = trace::zone("graph_build");
            let mut frame = self.renderer.begin_frame()?;
            draw(&mut frame)?;
            let image = frame.output()?;
            #[cfg(feature = "window-capture")]
            let readback = if let Some((tag, plane)) = tag {
                let (source, size) = match plane {
                    super::CapturePlane::DisplayColor | super::CapturePlane::DisplayAndDepth => {
                        (image.raw_image(), frame.output_extent)
                    }
                    #[cfg(feature = "quality-capture")]
                    super::CapturePlane::Quality => (image.raw_image(), frame.output_extent),
                    super::CapturePlane::SceneDepth => (
                        frame.depth.ok_or("frame has no scene depth")?,
                        frame.camera.extent,
                    ),
                    super::CapturePlane::SceneColorAndDepth => (
                        frame
                            .surface_view
                            .ok_or("frame has no native surface scene")?,
                        frame.camera.extent,
                    ),
                };
                let depth = if plane.paired() {
                    let source = frame.depth.ok_or("frame has no scene depth")?;
                    Some((
                        frame.graph().readback_image(super::PAIRED_DEPTH, source)?,
                        frame.camera.extent,
                    ))
                } else {
                    None
                };
                Some((
                    frame.graph().readback_image(super::READBACK, source)?,
                    tag,
                    size,
                    depth,
                ))
            } else {
                None
            };
            #[cfg(feature = "quality-capture")]
            let quality = if matches!(tag, Some((_, super::CapturePlane::Quality))) {
                Some(quality::Pending::record(&mut frame)?)
            } else {
                None
            };
            let feedback = frame.exposure_readback()?;
            frame.graph().export_frame_image(image.raw_image())?;
            #[cfg(feature = "frame-profiling")]
            drop(build);
            let submission = frame.submit()?;
            #[cfg(feature = "window-capture")]
            if let Some((pixels, tag_id, size, depth)) = readback {
                let buffer = self.capture.as_mut().expect("capture prepared");
                buffer.pending = Some(PendingCapture {
                    #[cfg(feature = "quality-capture")]
                    quality,
                    frame: submission.id(),
                    pixels,
                    tag: tag_id,
                    size,
                    depth,
                });
                buffer.plane = tag.expect("requested capture").1;
            }
            (submission, feedback)
        };
        #[cfg(feature = "frame-profiling")]
        {
            trace::submitted(receipt.id(), receipt.graph_id());
            if trace::is_recording() {
                self.renderer.drawing.trace_jobs();
            }
        }
        slot.accept(&receipt, feedback);
        self.presenter.queue_frame(&mut receipt)?;
        before_present();
        self.present_pending()
    }

    fn present_pending(&mut self) -> PipelineResult<PresentOutcome> {
        use crate::core::capacity::{CapacityRecovery, RuntimeCapacityKind};
        let mut present = || {
            self.presenter
                .present_frame(self.renderer.drawing.runtime())
        };
        #[cfg(feature = "frame-profiling")]
        let result = {
            let _scope = trace::zone("presentation");
            trace::presenting(&mut present)
        };
        #[cfg(not(feature = "frame-profiling"))]
        let result = present();
        match result {
            // The Vulkan blit and asset transfers can still own native execution
            // slots after a render result is ready. Keep the queued image intact.
            Err(e)
                if e.capacity().is_some_and(|c| {
                    c.resource == RuntimeCapacityKind::ExecutionSlots
                        && c.recovery == CapacityRecovery::ReleaseOwners
                }) =>
            {
                #[cfg(feature = "frame-profiling")]
                trace::count("retry.execution_slot", 1);
                Ok(PresentOutcome::NotReady)
            }
            result => {
                let outcome = result?;
                #[cfg(feature = "frame-profiling")]
                match outcome {
                    PresentOutcome::NotReady => (),
                    PresentOutcome::Presented { .. } => trace::outcome("presented"),
                    _ => trace::outcome("discarded"),
                }
                Ok(outcome)
            }
        }
    }
}
