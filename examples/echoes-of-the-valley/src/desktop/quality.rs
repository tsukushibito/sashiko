//! Isolated fixed-tick desktop adapter. Only step after the preceding
//! submission has retired. A paused host pumps OS events and IPC only.
use super::{Controls, Result, Session, VERTICAL_FOV, ViewId, WindowGame, WindowHost};
use crate::qa::Playback;
use sashiko::{
    inspect::{Session as Inspector, StdioPort, World},
    math::Vec3,
};
use sashiko_qa::{Controller, Frame, Info, Plane, Run};
use sashiko_renderer::core::PresentOutcome;
use serde_json::json;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn draw(host: &mut WindowHost<Controls>, s: &mut Session) -> Result<Frame> {
    let q = s.quality.as_mut().unwrap();
    let n = q.next_frame();
    // A slow readback, pause or disk write must not age clouds or auto
    // exposure. Use the accepted tick even when presenting it takes retries.
    let dt = Duration::from_secs_f64(1. / 60.);
    if let Some(pose) = q.camera() {
        s.app.game.view.eye = Vec3::from_array(pose.eye);
        s.app.game.view.forward = Vec3::from_array(pose.forward).normalize_or_zero();
    }
    if q.take_cut() {
        s.renderer.cut_camera(
            s.app
                .game
                .view
                .view(ViewId(0), s.size, VERTICAL_FOV, [0.08, 1350.])?
                .camera,
        )?;
    }
    s.sync_view()?;
    let start = Instant::now();
    let mut submitted = false;
    let mut retries = 0;
    let mut presented = false;
    loop {
        // The D3D12 debug layer can instrument pipelines lazily on their
        // first submission. This is a correctness run, not a frame budget.
        if start.elapsed()
            > Duration::from_secs(if cfg!(feature = "development-validation") {
                300
            } else {
                45
            })
        {
            return Err("QA present/readback timeout".into());
        }
        host.pump(Duration::ZERO);
        if host.closed() {
            return Err("window closed during draw".into());
        }
        if !presented {
            let outcome = if !submitted {
                s.renderer.draw_with_capture(
                    n.into(),
                    sashiko_renderer::CapturePlane::Quality,
                    |frame| {
                        frame.set_display_delta(dt);
                        s.view.draw(frame, Some(&mut s.hud), &s.app.game, &s.menu)?;
                        submitted = true;
                        Ok(())
                    },
                )?
            } else {
                s.renderer
                    .draw(|_| Err("retry attempted to advance temporal history twice".into()))?
            };
            match outcome {
                PresentOutcome::Presented { .. } => presented = true,
                PresentOutcome::RecreateRequired if submitted => {
                    // Retire the submitted pixels before applying the new size.
                    // Never draw again using an already consumed tick.
                    presented = true;
                    host.queue_resize(s.native.inner_size().into());
                }
                PresentOutcome::RecreateRequired => {
                    let size: [u32; 2] = s.native.inner_size().into();
                    if size != s.size && !size.contains(&0) {
                        s.resize(size, true)?;
                        s.sync_view()?;
                    }
                }
                _ => {
                    s.view.retry_transfer(&s.app.game, &mut s.renderer)?;
                }
            }
            if !presented {
                retries += 1;
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            s.presented(dt);
        }
        if let Some(capture) = s.renderer.take_capture()? {
            if capture.tag != u64::from(n) || capture.extent != s.size {
                return Err("mismatched frame tag or grid".into());
            }
            let (extent, depth) = capture.scene_depth.ok_or("missing QA scene depth")?;
            let a = capture.quality.ok_or("missing QA readback")?;
            let game = &s.app.game;
            let info = Info {
                frame: n,
                tick: n,
                clock: game.clock.to_string(),
                display: capture.extent,
                scene: extent,
                shadow: a.shadow_extent,
                history: a.history_extent,
                has_previous: a.previous.is_some(),
                view_projection: a.view_projection,
                eye: a.eye,
                jitter: a.jitter,
                previous_jitter: a.previous_jitter,
                exposure: a.pre_exposure,
                reused: a.reused,
                state: json!({
                    "environment":crate::weather::observation(game.weather.playback(),s.view.environment,game.player),
                    "occlusion": a.occlusion.map(|c| json!({
                        "early":c.early,"recovered":c.recovered,"hidden":c.hidden,
                    })),
                    "published":s.view.published_ready(game,&s.menu),"high":s.menu.settings.high,
                    "player":[game.player.x(),game.player.y(),game.player.z()],"retries":retries,
                    "forward":[game.view.forward.x(),game.view.forward.y(),game.view.forward.z()],
                    "submitted_ms":start.elapsed().as_secs_f64()*1000.,
                }),
            };
            let parts = s.view.take_parts();
            let frame = s
                .quality
                .as_mut()
                .unwrap()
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
            return Ok(frame);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn drive(
    host: &mut WindowHost<Controls>,
    game: &mut Session,
    port: &mut StdioPort<()>,
) -> Result<()> {
    let mut inspector = Inspector::new(Playback::new(game));
    loop {
        let paused = !inspector.world().host.quality.as_ref().unwrap().can_start();
        host.pump(if paused {
            Duration::from_millis(8)
        } else {
            Duration::ZERO
        });
        if host.closed() || !port.poll(&mut inspector) {
            return Err("QA client or window disconnected".into());
        }
        let s = &mut inspector.world_mut().host;
        if s.quit {
            return Err("game quit during QA".into());
        }
        let q = s.quality.as_ref().unwrap();
        if q.closing() {
            return Ok(());
        }
        if !q.can_start() {
            continue;
        }
        if let Some(extent) = host.take_resize()
            && extent != s.size
            && !extent.contains(&0)
        {
            s.resize(extent, false)?;
        }
        let actions = s
            .quality
            .as_mut()
            .unwrap()
            .begin()
            .map_err(|e| e.to_string())?;
        for command in actions {
            inspector.world_mut().input().unwrap().command(command)?;
        }
        inspector.step()?;
        let tick = inspector.tick();
        let s = &mut inspector.world_mut().host;
        if tick != u64::from(s.quality.as_ref().unwrap().next_frame()) {
            return Err("inspector tick mismatch".into());
        }
        let frame = draw(host, s)?;
        s.quality
            .as_mut()
            .unwrap()
            .complete(frame)
            .map_err(|e| e.to_string())?;
    }
}

/// A recapture keeps the input channel and the native window. The outer
/// loop drops the entire renderer and all streaming state before replay.
pub(super) struct Driver {
    pub(super) host: Option<WindowHost<Controls>>,
    port: StdioPort<()>,
    base: PathBuf,
    run: Run,
    sequence: u32,
    restart: bool,
}
impl Driver {
    pub(super) fn open(base: PathBuf, vulkan: bool) -> Result<Self> {
        let run = sashiko_qa::run_spec(&base).map_err(|e| e.to_string())?;
        if run.scenario.game != "valley" || run.api != if vulkan { "vulkan" } else { "d3d12" } {
            return Err("wrong QA game or backend".into());
        }
        Ok(Self {
            host: None,
            port: StdioPort::open(),
            base,
            run,
            sequence: 0,
            restart: false,
        })
    }
    pub(super) fn technique(&self) -> Result<super::Technique> {
        let technique = self
            .run
            .technique
            .as_deref()
            .map(str::parse)
            .transpose()?
            .unwrap_or_default();
        if technique == super::Technique::Deferred {
            return Err("deferred has no QA token and sun planes".into());
        }
        Ok(technique)
    }
    pub(super) fn occlusion(&self) -> Result<bool> {
        let forward_plus = self.technique()? == super::Technique::ForwardPlus;
        match self.run.occlusion.as_deref() {
            None => Ok(forward_plus),
            Some("two-pass") if forward_plus => Ok(true),
            Some("off") => Ok(false),
            _ => Err("two-pass occlusion requires Forward+".into()),
        }
    }
    pub(super) fn material_lod(&self) -> Result<sashiko_renderer::model::MaterialLodMode> {
        Ok(self
            .run
            .material_lod
            .as_deref()
            .map(str::parse)
            .transpose()?
            .unwrap_or_default())
    }
    pub(super) fn extent(&self) -> [u32; 2] {
        self.run.scenario.extent
    }
    pub(super) fn weather(&self) -> Option<crate::weather::Playback> {
        (self.run.scenario.route == "weather").then(crate::weather::Playback::day)
    }
    pub(super) fn restarting(&self) -> bool {
        self.restart
    }
    pub(super) fn close(self) -> Result<()> {
        Ok(self.port.finish()?)
    }
    pub(super) fn run(
        &mut self,
        host: WindowHost<Controls>,
        game: &mut Session,
        assets: &std::path::Path,
    ) -> Result<()> {
        use sashiko::inspect::QualityPort;
        self.restart = false;
        let mut run = self.run.clone();
        let root = if self.sequence == 0 {
            self.base.clone()
        } else {
            let path = self.base.join(format!("recapture-{:04}", self.sequence));
            std::fs::create_dir(&path)?;
            sashiko_qa::write_json(&path.join("run.json"), &run).map_err(|e| e.to_string())?;
            path
        };
        if game.size != run.scenario.extent {
            return Err(format!(
                "requested {:?}, received {:?}",
                run.scenario.extent, game.size
            )
            .into());
        }
        let rt = game.renderer.runtime_info();
        let gpu = if let Some(vk) = rt.as_vulkan() {
            let d = vk.device_info();
            json!({"name":d.name,"driver":d.driver_version_raw,"api":d.api_version,"vendor":d.vendor_id,"device":d.device_id})
        } else {
            let d = rt
                .as_d3d12()
                .ok_or("expected a native device")?
                .device_info();
            json!({"name":d.name,"driver":d.driver_version,"shader_model":d.shader_model,"vendor":d.vendor_id,"device":d.device_id})
        };
        run.machine["gpu"] = gpu;
        run.machine["validation"] = json!(cfg!(feature = "development-validation"));
        run.machine["settings"] = json!({
            "post": "balanced", "cascades": 4, "fov": VERTICAL_FOV,
            "technique": self.technique()?.as_str(),
            "occlusion": if self.occlusion()? { "two-pass" } else { "off" },
            "material_lod": self.material_lod()?.as_str(),
            "tick_hz": 60, "display_clock": "tick"
        });
        sashiko_qa::write_json(&root.join("device.json"), &run.machine)
            .map_err(|e| e.to_string())?;
        crate::valley::world::forest::sources(assets, game.app.game.world.layout(), &root)
            .map_err(|e| e.to_string())?;
        let end = run.scenario.end();
        let capabilities = sashiko_qa::HostCapabilities {
            routes: &["play", "weather"],
            input: true,
            camera: true,
            recapture: true,
        };
        let mut ctrl = Controller::new(&root, run, capabilities).map_err(|e| e.to_string())?;
        if self.sequence != 0 {
            sashiko_qa::write_json(&root.join("capabilities.json"), &ctrl.capabilities())
                .map_err(|e| e.to_string())?;
            ctrl.command(json!({"op":"step","ticks":end}))?;
        }
        game.quality = Some(ctrl);
        game.view.enable_quality();
        self.host = Some(host);
        drive(self.host.as_mut().unwrap(), game, &mut self.port)
    }
    pub(super) fn complete(
        &mut self,
        controller: Option<Controller>,
        result: Result<()>,
    ) -> Result<()> {
        let Some(mut ctrl) = controller else {
            return result;
        };
        let next = ctrl.take_recapture();
        ctrl.finish(result.as_ref().err().map(|e| e.to_string()))
            .map_err(|e| e.to_string())?;
        result?;
        if let Some(next) = next {
            self.run.scenario = next;
            self.sequence = self.sequence.checked_add(1).ok_or("too many recaptures")?;
            self.restart = true;
        }
        Ok(())
    }
}
