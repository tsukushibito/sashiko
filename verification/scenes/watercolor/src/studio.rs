//! Shared host for deterministic playback, capture and presentation.
#[cfg(feature = "pbr-compare")]
use crate::reference::Reference;
use crate::{
    artist::Artist,
    control::{Map, wash},
    settings::State,
    still::{self, Still},
    wait,
};
use sashiko_renderer::{
    PipelineResult,
    core::{
        capacity::Preparation,
        graph::{CompiledGraph, GraphPool},
        runtime::{ExecutionError, FrameSubmission, Runtime, RuntimeConfig, RuntimeLimits},
    },
    passes::output::SdrOutput,
};
use std::num::NonZeroUsize;
#[cfg(not(target_arch = "wasm32"))]
use {
    crate::{
        TIMEOUT,
        config::{Mode, Options},
    },
    sashiko_renderer::core::profiling::SubmissionMetrics,
    std::time::{Duration, Instant},
};

const CAPTURE: &str = "watercolor lab capture";

pub struct Studio {
    pub runtime: Runtime,
    size: [u32; 2],
    pool: GraphPool,
    scene: Still,
    artist: Option<Artist>,
    #[cfg(feature = "pbr-compare")]
    reference: Option<Reference>,
}

#[cfg(not(target_arch = "wasm32"))]
pub struct Sample {
    pub build: Duration,
    pub wait: Duration,
    pub metrics: Option<SubmissionMetrics>,
}

pub struct Plan<'a> {
    pub api: RuntimeConfig,
    pub frames: NonZeroUsize,
    pub size: [u32; 2],
    pub output: SdrOutput,
    pub map: Option<&'a Map>,
    pub readback: bool,
    pub watercolor: bool,
    #[cfg(feature = "pbr-compare")]
    pub compare: bool,
    #[cfg(target_arch = "wasm32")]
    pub stages: &'a crate::browser::Stages,
}

pub struct Setup {
    pub prep: Preparation,
    pub api: RuntimeConfig,
    pub limits: RuntimeLimits,
    size: [u32; 2],
    scene: Still,
    artist: Option<Artist>,
    #[cfg(feature = "pbr-compare")]
    reference: Option<Reference>,
}

fn padded([w, h]: [u32; 2]) -> u64 {
    (u64::from(w) * 4).next_multiple_of(256) * u64::from(h)
}

impl Setup {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare(opts: &Options, size: [u32; 2], display: bool) -> PipelineResult<Self> {
        Self::with_scene(opts, size, display, Still::new(None)?)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn with_scene(
        opts: &Options,
        size: [u32; 2],
        display: bool,
        scene: Still,
    ) -> PipelineResult<Self> {
        Self::plan(
            scene,
            Plan {
                api: opts.api,
                frames: NonZeroUsize::MIN,
                size,
                output: if display {
                    SdrOutput::display(opts.fxaa)
                } else {
                    SdrOutput::capture(opts.fxaa)
                },
                map: opts.map.as_ref(),
                readback: !matches!(opts.mode, Mode::Measure(_)),
                watercolor: !opts.state.pbr || display,
                #[cfg(feature = "pbr-compare")]
                compare: opts.state.pbr || opts.compare || display,
            },
        )
    }

    pub fn plan(scene: Still, plan: Plan<'_>) -> PipelineResult<Self> {
        let size = plan.size;
        let mut api = plan.api;
        let mut prep = Preparation::new(plan.frames);
        let artist = plan
            .watercolor
            .then(|| Artist::prepare(&scene, &plan, &mut prep))
            .transpose()?;
        #[cfg(feature = "pbr-compare")]
        let reference = plan
            .compare
            .then(|| Reference::prepare(&scene, &plan, &mut prep))
            .transpose()?;
        scene.meshes.reserve(&mut prep)?;
        scene.meshes.reserve_poses(
            &mut prep,
            scene
                .objects
                .iter()
                .filter_map(|obj| Some((obj.mesh, obj.pose?))),
        )?;
        let readback = if plan.readback {
            prep.reserve_readback(CAPTURE)?;
            padded(size)
        } else {
            0
        };
        // prepare_gpu uploads every mesh together, including resident skin bind
        // streams. The graph's inline upload budget excludes these owned bytes.
        let mut meshes = 0_u64;
        for object in &scene.objects {
            meshes = meshes
                .checked_add(scene.meshes.geometry(object.mesh)?.byte_len())
                .ok_or("mesh upload size overflow")?;
        }
        // Control images are uploaded separately, one per submission.
        let ctrl = plan
            .map
            .map_or(0, |map| padded(map.size).max(padded(wash::EXTENT)));
        api.fit_preparation(
            &prep,
            ctrl.max(meshes)
                .max(prep.graph_requirements().upload_bytes as u64),
            readback,
        )?;
        let limits = prep.runtime_limits(Default::default())?;
        Ok(Self {
            prep,
            api,
            limits,
            size,
            scene,
            artist,
            #[cfg(feature = "pbr-compare")]
            reference,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(self, opts: &Options, runtime: Runtime) -> PipelineResult<Studio> {
        pollster::block_on(self.initialize(opts.state, opts.map.as_ref(), runtime))
    }

    pub async fn initialize(
        mut self,
        state: State,
        map: Option<&Map>,
        mut runtime: Runtime,
    ) -> PipelineResult<Studio> {
        let camera = still::camera(self.size, state.orbit)?;
        let mut pool = GraphPool::new(self.limits.graph, 1)?;
        if let Some(id) = self.scene.meshes.prepare_gpu(&mut runtime, &mut pool)? {
            wait(&mut runtime, id).await?;
        }
        if let Some(artist) = &mut self.artist {
            artist
                .init(&mut runtime, &mut pool, &self.scene, camera, map)
                .await?;
        }
        #[cfg(feature = "pbr-compare")]
        if let Some(reference) = &mut self.reference {
            reference
                .init(&mut runtime, &mut pool, &self.scene, camera)
                .await?;
        }
        // Startup uploads are done. The frame slot has no retained upload imports.
        drop(pool);
        Ok(Studio {
            runtime,
            size: self.size,
            scene: self.scene,
            pool: GraphPool::new(self.limits.graph, 1)?,
            artist: self.artist,
            #[cfg(feature = "pbr-compare")]
            reference: self.reference,
        })
    }
}

impl Studio {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(opts: &Options) -> PipelineResult<Self> {
        let setup = Setup::prepare(opts, opts.size, false)?;
        let runtime = Runtime::new(setup.api, setup.limits, setup.prep.working_set())?;
        setup.start(opts, runtime)
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Returns an accepted display image when no CPU pixels are requested.
    /// Both paths retire the graph before reusing its single slot.
    pub fn draw(
        &mut self,
        state: State,
        pixels: Option<&mut [u8]>,
    ) -> PipelineResult<(FrameSubmission, Sample)> {
        let start = Instant::now();
        let mut build = Duration::ZERO;
        let (sent, read) = self.queue(state, pixels.is_some(), |rt, graph| {
            build = start.elapsed();
            rt.submit(graph)
        })?;
        let before_wait = Instant::now();
        let mut result = self
            .runtime
            .wait_for_frame(sent.id(), TIMEOUT)?
            .ok_or("frame timed out")?;
        let wait = before_wait.elapsed();
        if let (Some(read), Some(buffer)) = (read, pixels) {
            result.readback_into(read, buffer)?;
        }
        let metrics = result.metrics().copied();
        drop(result);
        self.scene.meshes.collect_gpu(&mut self.runtime)?;
        Ok((
            sent,
            Sample {
                build,
                wait,
                metrics,
            },
        ))
    }

    pub fn queue(
        &mut self,
        state: State,
        readback: bool,
        send: impl FnOnce(&mut Runtime, &CompiledGraph) -> Result<FrameSubmission, ExecutionError>,
    ) -> PipelineResult<(FrameSubmission, Option<PassHandle>)> {
        self.scene.animate(state.time)?;
        let camera = still::camera(self.size, state.orbit)?;
        let graph = self.pool.begin()?;
        if state.pbr {
            #[cfg(feature = "pbr-compare")]
            {
                let reference = self.reference.as_mut().ok_or("PBR was not prepared")?;
                let (g, mut update, color) =
                    reference.record(graph, &self.scene, camera, readback)?;
                let (sent, read) = submit(&mut self.runtime, g, color, readback, send)?;
                update.publish(&sent)?;
                Ok((sent, read))
            }
            #[cfg(not(feature = "pbr-compare"))]
            Err("PBR is disabled".into())
        } else {
            let artist = self.artist.as_mut().ok_or("watercolor was not prepared")?;
            let (g, mut update, color) =
                artist.record(graph, &self.scene, camera, state.settings, readback)?;
            let (sent, read) = submit(&mut self.runtime, g, color, readback, send)?;
            update.publish(&sent)?;
            Ok((sent, read))
        }
    }

    pub fn finish(mut self) -> PipelineResult<()> {
        if let Some(artist) = &mut self.artist {
            artist.clear(&mut self.runtime)?;
        }
        #[cfg(feature = "pbr-compare")]
        if let Some(reference) = &mut self.reference {
            reference.clear(&mut self.runtime)?;
        }
        self.scene.meshes.release_gpu(&mut self.runtime)?;
        self.runtime.collect_released_images()?;
        #[cfg(not(target_arch = "wasm32"))]
        validation(self.runtime)?;
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
impl sashiko_renderer::frames::browser::CanvasScene for Studio {
    fn runtime(&mut self) -> &mut Runtime {
        &mut self.runtime
    }

    fn collect(&mut self) -> PipelineResult<()> {
        self.scene.meshes.collect_gpu(&mut self.runtime)?;
        self.runtime.collect_released_images()?;
        Ok(())
    }
}

use sashiko_renderer::core::graph::{Graph, ImageHandle, PassHandle};
fn submit(
    rt: &mut Runtime,
    mut graph: Graph,
    color: ImageHandle,
    read: bool,
    send: impl FnOnce(&mut Runtime, &CompiledGraph) -> Result<FrameSubmission, ExecutionError>,
) -> PipelineResult<(FrameSubmission, Option<PassHandle>)> {
    let read = if read {
        Some(graph.readback_image(CAPTURE, color)?)
    } else {
        graph.export_frame_image(color)?;
        None
    };
    let plan = graph.compile()?;
    Ok((send(rt, &plan)?, read))
}

#[cfg(not(target_arch = "wasm32"))]
fn validation(runtime: Runtime) -> PipelineResult<()> {
    let strict = cfg!(feature = "development-validation");
    #[cfg(feature = "vulkan")]
    if let Some(vulkan) = runtime.as_vulkan() {
        let monitor = vulkan.validation_monitor();
        drop(runtime);
        let report = monitor.report();
        if !report.is_clean()
            || (strict
                && (report.core_validation != Some(true)
                    || report.synchronization_validation != Some(true)))
        {
            return Err(format!("unexpected Vulkan validation report {report:#?}").into());
        }
        if strict {
            println!("Vulkan core and synchronization validation clean through teardown");
        }
        return Ok(());
    }
    #[cfg(all(windows, feature = "d3d12"))]
    if let Some(d3d12) = runtime.as_d3d12() {
        let monitor = d3d12.validation_monitor();
        drop(runtime);
        let report = monitor.snapshot();
        if !report.is_clean()
            || report.debug_layer_enabled != strict
            || report.gpu_based_validation_enabled != strict
            || (strict && !report.teardown_checked)
        {
            return Err(format!("unexpected D3D12 validation report {report:#?}").into());
        }
        if strict {
            println!("D3D12 debug layer and GPU validation clean through teardown");
        }
        return Ok(());
    }
    unreachable!("a Runtime has a compiled backend");
}

#[cfg(any(
    all(test, not(target_arch = "wasm32")),
    all(target_arch = "wasm32", feature = "development-validation")
))]
pub(crate) mod tests;
