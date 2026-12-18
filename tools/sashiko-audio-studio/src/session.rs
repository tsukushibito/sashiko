//! The live playback session owns the device, active voice and published generations.
use crate::{
    Result, offline,
    protocol::{PREVIEW, Request, Source},
};
use sashiko_audio::{AudioController, AudioOutput, Level, MixGraph, MixSnapshot, VoiceId};
use serde_json::{Value, json};

pub struct Studio {
    controller: AudioController,
    output: AudioOutput,
    voice: Option<VoiceId>,
    levels: MixSnapshot,
    graph: MixGraph,
    generation: u64,
}

impl Studio {
    pub fn new(graph: MixGraph) -> Result<Self> {
        let (controller, renderer) = AudioController::with_mix(Default::default(), &graph)?;
        Ok(Self {
            controller,
            output: AudioOutput::new(renderer),
            voice: None,
            levels: MixSnapshot(vec![Level::default(); graph.0.len()]),
            graph,
            generation: 0,
        })
    }

    fn collect(&mut self) -> Result<()> {
        while let Some(e) = self.controller.poll() {
            if self.voice == Some(e.id) {
                self.voice = None;
                self.controller.unpublish("preview");
            }
        }
        while self.controller.poll_start().is_some() {}
        self.controller.collect_retired()?;
        Ok(())
    }

    fn preview(&mut self, source: Source, device: Option<&str>, looping: bool) -> Result<()> {
        let (clip, mut play) = source.prepare(false)?;
        play.looping = looping;
        if self.output.disconnected() || device.is_some_and(|name| name != self.output.name()) {
            self.output.connect(device)?;
        }
        self.generation += 1;
        let id = self
            .controller
            .publish("preview".into(), self.generation, String::new(), clip)?;
        let started = match self.voice {
            Some(old) => self.controller.crossfade(old, id, play, play.fade_in),
            None => self.controller.play(id, play),
        };
        if started.is_err() {
            self.controller.unpublish("preview");
            self.controller.collect_retired()?;
        }
        self.voice = Some(started?);
        Ok(())
    }

    pub fn request(&mut self, request: Request) -> Result<Value> {
        self.collect()?;
        match request {
            Request::Audio => return Ok(sashiko_inspector_core::audio::report(&self.controller)),
            Request::Graph => return Ok(json!(self.graph)),
            Request::Configure { graph } => *self = Self::new(graph)?,
            Request::Devices => return Ok(json!(AudioOutput::devices()?)),
            Request::Mix { levels } => {
                self.controller.snapshot(&levels, 480)?;
                self.levels = levels;
            }
            Request::Stop { fade } => {
                self.controller.stop_owner(PREVIEW, fade.unwrap_or(128))?;
                self.voice = None;
                self.controller.unpublish("preview");
            }
            Request::Pause { paused } => {
                self.controller.pause(self.voice.ok_or("idle")?, paused)?
            }
            Request::Seek { frame } => self.controller.seek(self.voice.ok_or("idle")?, frame)?,
            Request::Play {
                source,
                device,
                looping,
            } => self.preview(source, device.as_deref(), looping)?,
            Request::Wave(source) | Request::Verify(source) => {
                return offline::render(&self.graph, &self.levels, source, None);
            }
            Request::Export { source, out } => {
                return offline::render(&self.graph, &self.levels, source, Some(&out));
            }
        }
        Ok(json!(true))
    }
}
