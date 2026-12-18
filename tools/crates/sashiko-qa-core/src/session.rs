//! A host starts a tick, applies input, submits exactly one new frame and calls
//! complete only after the corresponding readback. Retries do not start ticks.
use crate::{
    Action, Camera, Frame, MAX_ACTIONS, MAX_TICKS, Recorder, Request, Result, Run, Summary, VIEWS,
};
use sashiko_inspect::{QualityPort, input::Command};
use serde_json::{Value, json};
use std::path::Path;

/// Only opt into the controls the game can actually apply. Observation
/// and deterministic stepping are common to all capture hosts.
#[derive(Default, Clone, Copy)]
pub struct HostCapabilities<'a> {
    pub routes: &'a [&'a str],
    pub input: bool,
    pub camera: bool,
    /// Restart streams, simulation and renderer on the same control channel.
    pub recapture: bool,
}

pub struct Controller {
    recorder: Recorder,
    through: u32,
    pending: bool,
    camera: Option<Camera>,
    cut: bool,
    tracking: Option<String>,
    last_track: Value,
    closing: bool,
    routes: Vec<String>,
    input: bool,
    pose: bool,
    rewind: bool,
    recapture: Option<crate::Scenario>,
}

impl Controller {
    pub fn new(root: &Path, run: Run, host: HostCapabilities<'_>) -> Result<Self> {
        if !host.routes.contains(&run.scenario.route.as_str()) {
            return Err("unsupported camera route".into());
        }
        if run.scenario.actions.iter().any(|a| match a {
            Action::Input { .. } => !host.input,
            Action::Camera { .. } => !host.camera,
            Action::Track { .. } => false,
        }) {
            return Err("scenario requires unavailable controls".into());
        }
        Ok(Self {
            recorder: Recorder::new(root, run)?,
            through: 0,
            pending: false,
            camera: None,
            cut: false,
            tracking: None,
            last_track: Value::Null,
            closing: false,
            rewind: host.recapture,
            input: host.input,
            pose: host.camera,
            recapture: None,
            routes: host.routes.iter().map(|s| s.to_string()).collect(),
        })
    }
    pub fn take_recapture(&mut self) -> Option<crate::Scenario> {
        self.recapture.take()
    }

    pub fn next_frame(&self) -> u32 {
        self.recorder.summary().checked + 1
    }
    pub fn route(&self) -> &str {
        &self.recorder.run.scenario.route
    }
    pub fn can_start(&self) -> bool {
        !self.closing && !self.pending && self.next_frame() <= self.through
    }
    pub fn closing(&self) -> bool {
        self.closing && !self.pending
    }
    pub fn pending(&self) -> bool {
        self.pending
    }
    pub fn camera(&self) -> Option<Camera> {
        self.camera
    }
    pub fn take_cut(&mut self) -> bool {
        std::mem::take(&mut self.cut)
    }
    pub fn begin(&mut self) -> Result<Vec<Command>> {
        if !self.can_start() {
            return Err("no QA step requested".into());
        }
        let n = self.next_frame();
        let mut input = Vec::new();
        let actions = &self.recorder.run.scenario.actions;
        let first = actions.partition_point(|a| a.tick() < n);
        for a in actions[first..].iter().take_while(|a| a.tick() == n) {
            match a {
                Action::Track { object, .. } => {
                    self.tracking = object.clone();
                    self.last_track = Value::Null;
                }
                Action::Input { command, .. } => {
                    input.push(serde_json::from_value(command.clone())?)
                }
                Action::Camera { pose, .. } => {
                    self.cut |= pose.is_none_or(|p| p.cut);
                    self.camera = *pose;
                }
            }
        }
        self.pending = true;
        Ok(input)
    }
    /// Reuse data from an expired context frame only after its writer
    /// relinquishes it. Captures never borrow a live GPU slot across ticks.
    pub fn copy<'a>(
        &mut self,
        info: crate::Info,
        parts: Vec<crate::Part>,
        source: impl Fn(crate::Plane) -> &'a [u8],
    ) -> Result<Frame> {
        Frame::reuse(self.recorder.spare.take(), info, parts, source)
    }

    pub fn complete(&mut self, frame: Frame) -> Result<()> {
        if !self.pending
            || self.next_frame() != frame.info.frame
            || frame.info.tick != frame.info.frame
        {
            return Err("unexpected capture identity".into());
        }
        let sample = self.recorder.push(frame, self.tracking.as_deref())?;
        if let Some(t) = sample.tracked {
            self.last_track = serde_json::to_value(t)?;
        }
        self.pending = false;
        Ok(())
    }
    pub fn finish(self, reason: Option<String>) -> Result<Summary> {
        let reason = reason.or_else(|| self.pending.then(|| "pending_readback".to_owned()));
        self.recorder.finish(reason)
    }
    fn append(&mut self, action: Action) -> std::result::Result<(), &'static str> {
        action.validate().map_err(|_| "BAD_ACTION")?;
        let actions = &mut self.recorder.run.scenario.actions;
        if actions.len() >= MAX_ACTIONS {
            return Err("CAPACITY");
        }
        let at = actions.partition_point(|v| v.tick() <= action.tick());
        actions.insert(at, action);
        Ok(())
    }
    pub fn status(&self) -> Value {
        let s = self.recorder.summary();
        json!({"run":self.recorder.root,"recapturing":self.recapture.is_some(),"frame":s.checked,"tick":s.checked,"pending":self.pending,"through":self.through,
            "paused":self.recapture.is_none() && !self.pending && !self.can_start(),"closing":self.closing,"tracking":self.tracking,
            "tracked":self.last_track,"failures":s.failures,"reviews":s.reviews,"verdict":s.verdict})
    }
}

impl QualityPort for Controller {
    fn capabilities(&self) -> Value {
        let mut operations = vec![
            "capabilities",
            "status",
            "step",
            "pause",
            "resume",
            "pick",
            "track",
            "capture",
            "preview",
            "objects",
            "texel",
            "close",
        ];
        if self.recorder.has_groups() {
            operations.push("members");
        }
        if self.input {
            operations.push("input");
        }
        if self.pose {
            operations.push("camera");
        }
        if self.rewind {
            operations.push("recapture");
        }
        json!({"version":1,"game":self.recorder.run.scenario.game,"routes":self.routes,
            "views":VIEWS,"space":"scene","operations":operations})
    }
    fn command(&mut self, request: Value) -> std::result::Result<Value, &'static str> {
        let cmd: Request = serde_json::from_value(request.clone()).map_err(|_| "BAD_REQUEST")?;
        let mut response = None;
        let n = self.recorder.summary().checked;
        let target = |ticks: u32| {
            n.checked_add(ticks)
                .filter(|&i| i <= MAX_TICKS)
                .ok_or("CAPACITY")
        };
        match cmd {
            Request::Status => return Ok(self.status()),
            Request::Capabilities => return Ok(self.capabilities()),
            Request::Input { .. } if !self.input => return Err("UNSUPPORTED"),
            Request::Camera { .. } if !self.pose => return Err("UNSUPPORTED"),
            _ if self.closing => return Err("CLOSING"),
            Request::Close => {
                self.closing = true;
            }
            Request::Pause => {
                self.through = n + u32::from(self.pending);
            }
            Request::Texel { view, pixel } => {
                let f = self.recorder.current().ok_or("NO_FRAME")?;
                response = Some(f.texel(&view, pixel).map_err(|_| "BAD_TEXEL")?);
            }
            Request::Pick { pixel } => {
                let f = self.recorder.current().ok_or("NO_FRAME")?;
                response = Some(f.pick(pixel).map_err(|_| "BAD_PIXEL")?);
            }
            Request::Members {
                object,
                offset,
                limit,
            } => {
                if !self.recorder.has_groups() {
                    return Err("UNSUPPORTED");
                }
                response = Some(
                    crate::members(&self.recorder.root, &object, offset, limit)
                        .map_err(|_| "UNKNOWN_GROUP")?,
                );
            }
            Request::Objects {
                prefix,
                lod,
                offset,
                limit,
            } => {
                let f = self.recorder.current().ok_or("NO_FRAME")?;
                response = Some(f.objects(&prefix, lod, offset, limit));
            }
            Request::Track { object } => {
                if let Some(id) = &object
                    && !self
                        .recorder
                        .current()
                        .is_some_and(|f| f.parts.iter().any(|p| &p.object == id))
                {
                    return Err("OBJECT_GONE");
                }
                self.append(Action::Track {
                    tick: target(1)?,
                    object: object.clone(),
                })?;
                self.tracking = object;
                self.last_track = Value::Null;
            }
            _ if self.pending || self.can_start() => return Err("RUNNING"),
            Request::Preview { view, crop } => {
                let f = self.recorder.current().ok_or("NO_FRAME")?;
                let pic = f.picture(&view, crop, None).map_err(|_| "BAD_PREVIEW")?;
                // One scratch image per session. Paths and names are never
                // supplied over IPC. The previous preview survives IO failure.
                let temp = self.recorder.root.join("preview.tmp");
                let path = self.recorder.root.join("preview.png");
                pic.save(&temp).map_err(|_| "SAVE_FAILED")?;
                std::fs::rename(&temp, &path).map_err(|_| "SAVE_FAILED")?;
                response = Some(
                    json!({"frame":n,"view":view,"extent":pic.extent,"crop":crop,"path":path}),
                );
            }
            Request::Recapture { from, frames } => {
                if !self.rewind {
                    return Err("UNSUPPORTED");
                }
                let replay = self
                    .recorder
                    .run
                    .scenario
                    .interval(from, frames)
                    .map_err(|_| "BAD_INTERVAL")?;
                if replay.end() > n {
                    return Err("INTERVAL_NOT_RECORDED");
                }
                self.recapture = Some(replay);
                self.closing = true;
            }
            Request::Resume => self.through = MAX_TICKS,
            Request::Step { ticks } => self.through = target(ticks)?,
            Request::Input { command } => self.append(Action::Input {
                tick: target(1)?,
                command,
            })?,
            Request::Camera { pose } => self.append(Action::Camera {
                tick: target(1)?,
                pose,
            })?,
            Request::Capture { frames } => {
                let end = target(frames)?;
                if frames == 0 && n == 0 {
                    return Err("NO_FRAME");
                }
                self.recorder.keep(end).map_err(|_| "SAVE_FAILED")?;
                self.through = end;
            }
        }
        self.recorder.log(&request).map_err(|_| "LOG_FAILED")?;
        Ok(response.unwrap_or_else(|| self.status()))
    }
}
