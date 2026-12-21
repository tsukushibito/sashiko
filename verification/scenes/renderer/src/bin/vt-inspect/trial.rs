//! Single-view, headless wall time. Never wait for an individual page upload.
//! A completed view supplies the demand set for the *next* frame.
#[path = "../../../../../../crates/sashiko-renderer/examples/support/procedural.rs"]
mod procedural;
use super::{
    Args, DIVISOR, TIMEOUT,
    report::{Results, Timings, Trace},
    residency::{Bindings, FRAMES},
    validation,
    workload::Workload,
};
use sashiko_asset::vt::Residency;
use sashiko_renderer::{
    PipelineResult,
    core::{
        capacity::{GraphRequirements, ResourceClass, WorkingSet},
        graph::ImageDesc,
    },
    mesh::{MeshCapacity, MeshData, Meshes},
    passes::vt::{FeedbackDraw, FeedbackProgram, FeedbackRaster},
    pipeline::*,
    scene::RenderObject,
};
use std::{path::Path, time::Instant};

use sashiko_renderer::core::profiling::{GpuTiming, PassProfiler};
fn duration(t: GpuTiming) -> PipelineResult<std::time::Duration> {
    match t {
        GpuTiming::Available { elapsed, .. } => Ok(elapsed),
        _ => Err("invalid timestamp".into()),
    }
}
fn drain_profiles(
    collector: &PassProfiler,
    output: &mut Vec<super::report::GraphTime>,
) -> PipelineResult<()> {
    while let Some(sample) = collector.take() {
        let mut total = super::report::GraphTime {
            graph: sample.graph_id(),
            gpu_us: duration(sample.total())?.as_secs_f64() * 1e6,
            ..Default::default()
        };
        for (name, t) in sample.passes() {
            let us = duration(t)?.as_secs_f64() * 1e6;
            if name.contains("feedback") {
                total.feedback_us += us;
            }
            if name.contains("opaque") {
                total.opaque_us += us;
            }
        }
        output.push(total);
    }
    Ok(())
}

pub fn run(
    opts: &Args,
    scene: &Workload,
    mode: Residency,
    trace: &mut Trace,
) -> PipelineResult<serde_json::Value> {
    let (mut maps, mut rt) = Bindings::load(opts, scene, mode)?;
    let mut meshes = Meshes::new(MeshCapacity {
        meshes: scene.pieces.len(),
        retired_mesh_versions: 1,
    })?;
    let mut objects = Vec::new();
    for piece in &scene.pieces {
        let mut mesh = MeshData::pbr(&piece.vertices, &piece.indices)?;
        let lightmap = !piece.uv2.is_empty();
        if lightmap {
            mesh = mesh.with_lightmap_uvs(&piece.uv2)?;
        }
        let mut object = RenderObject::new(meshes.create(mesh)?, maps.handle);
        if lightmap {
            object = object.with_lightmap(piece.asset as u32);
        }
        objects.push(object);
    }
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../crates/sashiko-renderer/standard-shaders");
    let format = opts.config()?.shader_format();
    let mut feedback = if maps.stream.is_some() {
        let program = FeedbackProgram::import(format, |module| -> PipelineResult<_> {
            Ok(std::fs::read(
                directory
                    .join(format.asset_directory())
                    .join(format!("{module}.{}", format.extension())),
            )?)
        })?;
        Some(FeedbackRaster::new(
            program,
            opts.screen,
            DIVISOR,
            objects.len(),
        )?)
    } else {
        None
    };
    let shaders = procedural::load(format, directory)?;
    let mut builder = RendererSetup::standard(scene.camera(0, opts.frames)?, shaders);
    builder.frames_in_flight = FRAMES;
    builder.mesh_upload_bytes = 8 << 20;
    let mut setup =
        builder.prepare(SceneAssets::new(&mut meshes, &mut maps.materials, &objects))?;
    let prep = setup.preparation_mut();
    for &desc in &maps.images {
        prep.add_working_set(WorkingSet {
            resources: &[ResourceClass::Image { desc, count: 1 }],
            ..Default::default()
        })?;
    }
    prep.add_graph_requirements(GraphRequirements::imports(
        "material texture",
        maps.images.len(),
        1,
    )?)?;
    if let Some(pass) = &feedback {
        pass.prepare(prep)?;
        let [w, h] = pass.extent();
        setup.reserve_readback("feedback", ImageDesc::rgba8(w, h))?;
    }
    if opts.capture {
        setup.reserve_readback(
            "linear HDR",
            ImageDesc::rgba16_float(opts.screen[0], opts.screen[1]),
        )?;
    }
    setup.prepare_runtime(&mut rt)?;
    let mut renderer = setup.begin_with_runtime(rt)?.wait()?;
    let collector = opts
        .profile
        .then(|| sashiko_renderer::core::profiling::PassProfiler::new(8, 512, 32768));
    if let Some(c) = &collector {
        renderer.runtime().set_pass_profiler(Some(c.clone()))?;
        renderer.runtime().set_profiling(true)?;
    }
    let mut draws = Vec::with_capacity(if feedback.is_some() { objects.len() } else { 0 });
    let mut results = Results::new(opts, mode);
    const WARMUP: usize = 12;
    let mut queue = std::collections::VecDeque::with_capacity(2);
    // A paired run submits the next view before collecting the older one.
    // Keep transfer retirement independent of the view fence.
    let mut graph_times = Vec::with_capacity(2 * (WARMUP + opts.frames) + 4);
    let mut view_ids = Vec::with_capacity(opts.frames);
    let count = WARMUP + opts.frames;
    for step in 0..count + usize::from(opts.pipelined) {
        #[cfg(feature = "memory-profiling")]
        let memory = sashiko_renderer::core::measurement::Snapshot::now();
        let start = Instant::now();
        if step < count {
            let active = step >= WARMUP;
            let index = step.saturating_sub(WARMUP);
            let camera = scene.camera(index, opts.frames)?;
            let capture = active && results.capture(index).is_some();
            let changed = active
                && maps.update(
                    renderer.runtime(),
                    &scene.assets,
                    trace.previous(index),
                    opts.transfer,
                )?;
            let input = SceneInput::new(&meshes, &maps.materials, &objects).with_sun(scene.sun);
            let input = if scene.assets[0].flags.is_some() {
                input.with_baked_lighting(&maps.maps, 0.)
            } else {
                input
            };
            if changed {
                let (driver, _, _) = renderer.parts_mut();
                driver.prepare_scene(driver.pipeline_for_view(camera.id)?, input)?;
            }
            let mut frame = renderer.begin_frame()?;
            let request = if let Some(pass) = &mut feedback {
                draws.clear();
                for (object, piece) in objects.iter().zip(&scene.pieces) {
                    let mut draw = FeedbackDraw::new(
                        meshes.import(frame.graph(), object.mesh)?,
                        object.transform,
                        maps.targets[piece.asset],
                    );
                    if object.lightmap.is_some() {
                        draw.uv = Some(meshes.import_lightmap_uvs(frame.graph(), object.mesh)?);
                    }
                    draws.push(draw);
                }
                pass.record(frame.graph(), camera.camera, &draws)?
            } else {
                None
            };
            let bound = frame.bind_for_view(camera.id, input)?;
            let output = frame.draw_view(bound, &camera)?;
            // Always keep the shaded pass alive, including views without a PNG.
            frame.graph().export_frame_image(output.color)?;
            let capture = if capture {
                Some(frame.graph().readback_image("linear HDR", output.color)?)
            } else {
                None
            };
            let ticket = frame.submit()?;
            if active {
                view_ids.push(ticket.graph_id());
            }
            queue.push_back((ticket.id(), step, request, capture, start.elapsed()));
            if opts.pipelined && queue.len() < 2 {
                continue;
            }
        }
        let (frame, issued, request, capture, submit) = queue.pop_front().unwrap();
        let active = issued >= WARMUP;
        let index = issued.saturating_sub(WARMUP);
        let mut still = results.capture(index);
        let mut done = renderer
            .runtime()
            .wait_for_frame(frame, TIMEOUT)?
            .ok_or("view timeout")?;
        let gpu = done.metrics().map(|m| duration(m.gpu)).transpose()?;
        if let Some(read) = capture {
            done.readback_into(read, &mut still.as_mut().unwrap().hdr)?;
        }
        let feedback_start = Instant::now();
        if let (Some(pass), Some(read), Some(stream)) = (&mut feedback, request, &mut maps.stream) {
            let samples = pass.read(&mut done, read)?;
            if active {
                stream.begin_requests();
                stream.feedback(samples)?;
                stream.dispatch()?;
            }
        }
        let feedback_time = feedback_start.elapsed();
        drop(done);
        let times = Timings {
            interval: start.elapsed(),
            gpu,
            submit,
            feedback: feedback_time,
        };
        if active {
            #[cfg(feature = "memory-profiling")]
            let delta = sashiko_renderer::core::measurement::Snapshot::now().since(memory);
            let coverage = trace.measure(index, &maps, feedback.as_ref(), still)?;
            results.record(&maps, times, coverage)?;
            #[cfg(feature = "memory-profiling")]
            results.memory.accumulate(delta);
        }
        if let Some(c) = &collector {
            drain_profiles(c, &mut graph_times)?;
        }
    }
    let bytes = maps.bytes;
    maps.drain(renderer.runtime())?;
    if let Some(c) = &collector {
        drain_profiles(c, &mut graph_times)?;
    }
    results.set_profiles(&view_ids, &graph_times)?;
    let mut rt = renderer.into_runtime()?;
    meshes.release_gpu(&mut rt)?;
    maps.materials.clear(&mut rt)?;
    drop((maps, meshes, feedback));
    validation::check_validation(rt)?;
    results.finish(opts, mode, bytes)
}
