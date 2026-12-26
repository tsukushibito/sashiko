//! Shared host for capture, deterministic playback and the Win32 presenter.
#[cfg(feature = "pbr-compare")]
use crate::reference::Reference;
use crate::{
    TIMEOUT,
    artist::Artist,
    config::{Mode, Options, State},
    still::{self, Still},
    wait,
};
use sashiko_renderer::{
    PipelineResult,
    core::{
        capacity::Preparation,
        graph::GraphPool,
        profiling::SubmissionMetrics,
        runtime::{FrameSubmission, Runtime, RuntimeConfig, RuntimeLimits},
    },
    passes::output::SdrOutput,
};
use std::{
    num::NonZeroUsize,
    time::{Duration, Instant},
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

pub struct Sample {
    pub build: Duration,
    pub wait: Duration,
    pub metrics: Option<SubmissionMetrics>,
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
    pub fn prepare(opts: &Options, size: [u32; 2], display: bool) -> PipelineResult<Self> {
        Self::with_scene(opts, size, display, Still::new()?)
    }

    fn with_scene(
        opts: &Options,
        size: [u32; 2],
        display: bool,
        scene: Still,
    ) -> PipelineResult<Self> {
        let mut api = opts.api;
        let output = if display {
            SdrOutput::display(opts.fxaa)
        } else {
            SdrOutput::capture(opts.fxaa)
        };
        let mut prep = Preparation::new(NonZeroUsize::MIN);
        let artist = if !opts.state.pbr || display {
            Some(Artist::prepare(
                &scene,
                api,
                size,
                output,
                &mut prep,
                opts.map.as_ref(),
            )?)
        } else {
            None
        };
        #[cfg(feature = "pbr-compare")]
        let reference = if opts.state.pbr || opts.compare || display {
            Some(Reference::prepare(&scene, api, size, output, &mut prep)?)
        } else {
            None
        };
        scene.meshes.reserve(&mut prep)?;
        scene.meshes.reserve_poses(
            &mut prep,
            scene
                .objects
                .iter()
                .filter_map(|obj| Some((obj.mesh, obj.pose?))),
        )?;
        let readback = if matches!(opts.mode, Mode::Measure(_)) {
            0
        } else {
            prep.reserve_readback(CAPTURE)?;
            padded(size)
        };
        let ctrl = opts.map.as_ref().map_or(0, |map| padded(map.size));
        api.fit_preparation(
            &prep,
            ctrl.max(prep.graph_requirements().upload_bytes as u64)
                .max(4 << 20),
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

    pub fn start(mut self, opts: &Options, mut runtime: Runtime) -> PipelineResult<Studio> {
        let camera = still::camera(self.size, opts.state.orbit)?;
        let mut pool = GraphPool::new(self.limits.graph, 1)?;
        if let Some(id) = self.scene.meshes.prepare_gpu(&mut runtime, &mut pool)? {
            wait(&mut runtime, id)?;
        }
        if let Some(artist) = &mut self.artist {
            artist.init(
                &mut runtime,
                &mut pool,
                &self.scene,
                camera,
                opts.map.as_ref(),
            )?;
        }
        #[cfg(feature = "pbr-compare")]
        if let Some(reference) = &mut self.reference {
            reference.init(&mut runtime, &mut pool, &self.scene, camera)?;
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
    pub fn new(opts: &Options) -> PipelineResult<Self> {
        let setup = Setup::prepare(opts, opts.size, false)?;
        let runtime = Runtime::new(setup.api, setup.limits, setup.prep.working_set())?;
        setup.start(opts, runtime)
    }

    /// Returns an accepted display image when no CPU pixels are requested.
    /// Both paths retire the graph before reusing its single slot.
    pub fn draw(
        &mut self,
        state: State,
        pixels: Option<&mut [u8]>,
    ) -> PipelineResult<(FrameSubmission, Sample)> {
        let start = Instant::now();
        self.scene.animate(state.time)?;
        let camera = still::camera(self.size, state.orbit)?;
        let graph = self.pool.begin()?;
        let (sent, read, build) = if state.pbr {
            #[cfg(feature = "pbr-compare")]
            {
                let reference = self.reference.as_mut().ok_or("PBR was not prepared")?;
                let (g, mut update, color) =
                    reference.record(graph, &self.scene, camera, pixels.is_some())?;
                let (sent, read, build) =
                    submit(&mut self.runtime, g, color, pixels.is_some(), start)?;
                update.publish(&sent)?;
                (sent, read, build)
            }
            #[cfg(not(feature = "pbr-compare"))]
            return Err("PBR is disabled".into());
        } else {
            let artist = self.artist.as_mut().ok_or("watercolor was not prepared")?;
            let (g, mut update, color) =
                artist.record(graph, &self.scene, camera, state.settings, pixels.is_some())?;
            let (sent, read, build) = submit(&mut self.runtime, g, color, pixels.is_some(), start)?;
            update.publish(&sent)?;
            (sent, read, build)
        };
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
        validation(self.runtime)
    }
}

use sashiko_renderer::core::graph::{Graph, ImageHandle, PassHandle};
fn submit(
    rt: &mut Runtime,
    mut graph: Graph,
    color: ImageHandle,
    read: bool,
    start: Instant,
) -> PipelineResult<(FrameSubmission, Option<PassHandle>, Duration)> {
    let read = if read {
        Some(graph.readback_image(CAPTURE, color)?)
    } else {
        graph.export_frame_image(color)?;
        None
    };
    let plan = graph.compile()?;
    let build = start.elapsed();
    Ok((rt.submit(&plan)?, read, build))
}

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

#[cfg(test)]
mod tests;
