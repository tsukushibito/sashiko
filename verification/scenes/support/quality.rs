use super::{CapturePlane, Controls, Result, Stage, WAIT, WindowHost, WindowRenderer};
use sashiko::inspect::{Journal, Object, ObjectId, QualityPort, Schema, Value, World};
use sashiko_inspector_core::{Session, StdioPort};
use sashiko_qa_core::{Controller, HostCapabilities, Info, Plane};
use sashiko_renderer_pbr::{WindowCapture, core::PresentOutcome};
use serde_json::json;
use std::{
    path::Path,
    time::{Duration, Instant},
};

// The inspector owns stepping. All selection and tracking use rendered IDs.
struct Playback(Controller);
impl World for Playback {
    type Facts = ();
    fn quality(&mut self) -> Option<&mut dyn QualityPort> {
        Some(&mut self.0)
    }
    fn schemas(&self) -> &'static [Schema] {
        &[]
    }
    fn find(&self, _: Option<&str>, _: usize, _: usize, _: &mut dyn FnMut(Object<'_>)) {}
    fn object_type(&self, _: ObjectId) -> Option<&'static str> {
        None
    }
    fn read(&self, _: ObjectId, _: &str) -> Option<Value<'_>> {
        None
    }
    fn step(&mut self, _: &mut dyn Journal<()>) -> std::result::Result<(), &'static str> {
        self.0.begin().map_err(|_| "QA_STEP")?;
        Ok(())
    }
}

fn record(ctrl: &mut Controller, stage: &Stage, capture: WindowCapture<'_>) -> Result<()> {
    let n = ctrl.next_frame();
    let (extent, depth) = capture.scene_depth.ok_or("missing scene depth")?;
    let a = capture.quality.ok_or("missing quality planes")?;
    let (parts, state) = stage.observation(n);
    let info = Info {
        frame: n,
        tick: n,
        clock: n.to_string(),
        display: capture.extent,
        scene: extent,
        shadow: a.shadow_extent,
        vsm: a
            .virtual_shadow
            .map(|v| {
                sashiko_qa_core::VirtualShadow::inspect(
                    v.origins, v.table, v.requests, v.owners, v.atlas,
                )
            })
            .transpose()
            .map_err(|e| e.to_string())?,
        history: a.history_extent,
        has_previous: a.previous.is_some(),
        view_projection: a.view_projection,
        eye: a.eye,
        jitter: a.jitter,
        previous_jitter: a.previous_jitter,
        exposure: a.pre_exposure,
        reused: a.reused,
        state,
    };
    let frame = ctrl
        .copy(info, parts, |p| match p {
            Plane::Color => capture.bytes,
            Plane::Depth => depth,
            Plane::Scene => a.scene,
            Plane::Motion => a.motion,
            Plane::Identity => a.identity,
            Plane::Sun => a.sun,
            Plane::History => a.history,
            Plane::Statistics => a.statistics,
            Plane::Decision => a.decision,
            Plane::Previous => a.previous.map_or(&[][..], |pair| pair.0),
            Plane::PreviousStatistics => a.previous.map_or(&[][..], |pair| pair.1),
            Plane::Shadow0 => a.shadows[0],
            Plane::Shadow1 => a.shadows[1],
            Plane::Shadow2 => a.shadows[2],
            Plane::Shadow3 => a.shadows[3],
        })
        .map_err(|e| e.to_string())?;
    ctrl.complete(frame).map_err(|e| e.to_string().into())
}

// Keep the simulation tick, capture tag and submission paired even if
// presentation or the readback needs more than one poll.
pub(super) fn present(
    host: &mut WindowHost<Controls>,
    renderer: &mut WindowRenderer,
    stage: &mut Stage,
    n: u32,
    plane: Option<CapturePlane>,
    record: impl FnOnce(&Stage, WindowCapture<'_>) -> Result<()>,
) -> Result<()> {
    let start = Instant::now();
    let mut submitted = false;
    let mut presented = false;
    loop {
        host.pump(Duration::ZERO);
        if start.elapsed() > WAIT || host.closed() {
            return Err("capture interrupted or timed out".into());
        }
        if !presented {
            let outcome = if submitted {
                renderer.draw(|_| Err("unexpected second submission".into()))?
            } else {
                let draw = |frame: &mut super::Frame<'_>| {
                    stage.draw(frame)?;
                    submitted = true;
                    Ok(())
                };
                if let Some(plane) = plane {
                    renderer.draw_with_capture(n.into(), plane, draw)?
                } else {
                    renderer.draw(draw)?
                }
            };
            match outcome {
                PresentOutcome::Presented { .. } if plane.is_none() => return Ok(()),
                PresentOutcome::Presented { .. } => presented = true,
                PresentOutcome::RecreateRequired => return Err("capture surface changed".into()),
                _ => (),
            }
        }
        if presented && let Some(capture) = renderer.take_capture()? {
            if capture.tag != u64::from(n) {
                return Err("capture tick mismatch".into());
            }
            return record(stage, capture);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn drive(
    mut host: WindowHost<Controls>,
    renderer: &mut WindowRenderer,
    stage: &mut Stage,
    session: &mut Session<Playback>,
    port: &mut StdioPort<()>,
) -> Result<()> {
    while !session.world().0.closing() {
        let busy = session.world().0.can_start();
        host.pump(if busy {
            Duration::ZERO
        } else {
            Duration::from_millis(4)
        });
        if host.closed() || !port.poll(session) {
            return Err("QA client or window closed".into());
        }
        if !session.world().0.can_start() {
            continue;
        }
        session.step()?;
        let n = session.world().0.next_frame();
        if session.tick() != u64::from(n) {
            return Err("inspector tick mismatch".into());
        }
        stage.update(renderer, n, true)?;
        present(
            &mut host,
            renderer,
            stage,
            n,
            Some(CapturePlane::Quality),
            |stage, capture| record(&mut session.world_mut().0, stage, capture),
        )?;
    }
    Ok(())
}

pub(super) fn serve(
    root: &Path,
    mut run: sashiko_qa_core::Run,
    routes: &[&str],
    settings: serde_json::Value,
    host: WindowHost<Controls>,
    mut renderer: WindowRenderer,
    mut stage: Stage,
) -> Result<()> {
    let runtime = renderer.runtime_info();
    run.machine["gpu"] = if let Some(vk) = runtime.as_vulkan() {
        let d = vk.device_info();
        json!({"name":d.name, "driver":d.driver_version_raw, "vendor":d.vendor_id, "device":d.device_id})
    } else {
        let d = runtime.as_d3d12().ok_or("missing device")?.device_info();
        json!({"name":d.name, "driver":d.driver_version, "vendor":d.vendor_id, "device":d.device_id})
    };
    run.machine["validation"] = json!(cfg!(feature = "development-validation"));
    run.machine["settings"] = settings;
    sashiko_qa_core::write_json(&root.join("device.json"), &run.machine)
        .map_err(|e| e.to_string())?;
    let ctrl = Controller::new(
        root,
        run,
        HostCapabilities {
            routes,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let mut port = StdioPort::open();
    let mut session = Session::new(Playback(ctrl));
    let result = drive(host, &mut renderer, &mut stage, &mut session, &mut port);
    let closed = stage.finish(renderer);
    let result = result.and(closed);
    session
        .into_world()
        .0
        .finish(result.as_ref().err().map(|e| e.to_string()))
        .map_err(|e| e.to_string())?;
    port.finish()?;
    result
}
