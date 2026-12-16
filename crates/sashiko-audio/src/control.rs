//! Game-side reservations, resource ownership and bounded command submission.
mod publication;

use crate::{
    AudioClip, AudioConfig, AudioEmitter, AudioError, AudioEvent, AudioListener, AudioRenderer,
    AudioStats, BusId, ClipId, MixGraph, MixSnapshot, Play, Result, StartNotice, VoiceId,
    command::{Command, Edit, Return},
    config, mix,
    status::Status,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering::Relaxed},
};

struct Entry {
    clip: Arc<AudioClip>,
    id: ClipId,
    last: Option<u64>,
}

#[derive(Clone, Copy)]
struct Reservation {
    voice: VoiceId,
    clip: ClipId,
    play: Play,
}

/// Game-side owner of clip registrations and pending or playing voices.
pub struct AudioController {
    parents: Vec<Option<BusId>>,
    started: Consumer<StartNotice>,
    commands: Producer<Command>,
    done: Consumer<Return>,
    status: Arc<Status>,
    config: AudioConfig,
    catalog: Vec<Option<Entry>>,
    publications: publication::Publications,
    reservations: Vec<Option<Reservation>>,
    generation: u64,
    engine: u64,
    bytes: usize,
    rejected: u64,
}
impl AudioController {
    pub fn new(config: AudioConfig) -> Result<(Self, AudioRenderer)> {
        Self::with_mix(config, &MixGraph::default())
    }
    pub fn with_mix(config: AudioConfig, graph: &MixGraph) -> Result<(Self, AudioRenderer)> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        config.validate()?;
        let mixer = mix::Mixer::build(graph)?;
        let (tx, rx) = RingBuffer::new(config.commands);
        // Exactly one return per reservation. A slot stays reserved until its return is consumed.
        let (done, events) = RingBuffer::new(config.logical);
        let status = Arc::new(Status::new(graph.0.len(), config.logical));
        let (notify, started) = RingBuffer::new(config.logical);
        let renderer = AudioRenderer::new(config, rx, done, status.clone(), notify, mixer);
        Ok((
            Self {
                parents: graph.0.iter().map(|b| b.parent).collect(),
                started,
                engine: NEXT.fetch_add(1, Relaxed),
                commands: tx,
                done: events,
                status,
                config,
                catalog: (0..config.clips).map(|_| None).collect(),
                publications: Default::default(),
                reservations: vec![None; config.logical],
                generation: 0,
                bytes: 0,
                rejected: 0,
            },
            renderer,
        ))
    }
    pub fn register(&mut self, clip: AudioClip) -> Result<ClipId> {
        let slot = self
            .catalog
            .iter()
            .position(Option::is_none)
            .ok_or(AudioError::ClipLimit)?;
        if clip.bytes() > self.config.memory_bytes - self.bytes {
            return Err(AudioError::MemoryLimit);
        }
        self.generation += 1;
        let id = ClipId {
            slot,
            generation: self.generation,
            engine: self.engine,
        };
        self.bytes += clip.bytes();
        self.catalog[slot] = Some(Entry {
            clip: Arc::new(clip),
            id,
            last: None,
        });
        Ok(id)
    }
    /// Unload a registration and its publication, if any. Pending commands, voices
    /// and unconsumed completions keep both intact until their last reference is gone.
    pub fn unload(&mut self, id: ClipId) -> Result<()> {
        self.release(id)?;
        self.publications.forget(id);
        Ok(())
    }
    fn release(&mut self, id: ClipId) -> Result<()> {
        let entry = self.entry(id)?;
        if Arc::strong_count(&entry.clip) != 1 {
            return Err(AudioError::InUse);
        }
        self.bytes -= entry.clip.bytes();
        self.catalog[id.slot] = None;
        Ok(())
    }
    fn entry(&self, id: ClipId) -> Result<&Entry> {
        self.catalog
            .get(id.slot)
            .and_then(Option::as_ref)
            .filter(|e| e.id == id)
            .ok_or(AudioError::StaleClip)
    }
    fn send(&mut self, c: Command) -> Result<()> {
        if self.commands.is_abandoned() {
            return Err(AudioError::Disconnected);
        }
        self.commands.push(c).map_err(|_| AudioError::QueueFull)
    }
    pub fn clock(&self) -> u64 {
        self.status.clock.load(Relaxed)
    }
    pub fn stats(&self) -> AudioStats {
        AudioStats {
            clock: self.clock(),
            active: self.status.active.load(Relaxed) as usize,
            physical: self.status.physical.load(Relaxed) as usize,
            underruns: self.status.underruns.load(Relaxed),
            rejected: self.rejected,
            missed_starts: self.status.missed_starts.load(Relaxed),
            bytes: self.bytes,
        }
    }
    pub fn play(&mut self, clip: ClipId, p: Play) -> Result<VoiceId> {
        let r = self.start(clip, p);
        if r.is_err() {
            self.rejected += 1
        }
        r
    }
    fn start(&mut self, clip: ClipId, p: Play) -> Result<VoiceId> {
        let e = self.entry(clip)?;
        p.validate(self.parents.len())?;
        let at = p.at.max(self.clock());
        // Independent cursors need independent seek windows. A second instance must
        // prepare a separate streamer rather than silently thrashing the first.
        if e.clip.cache.is_some() && self.reservations.iter().flatten().any(|r| r.clip == clip) {
            return Err(AudioError::StreamBusy);
        }
        if e.last.is_some_and(|t| at.saturating_sub(t) < p.interval)
            || p.limit != 0
                && self
                    .reservations
                    .iter()
                    .flatten()
                    .filter(|r| r.clip == clip)
                    .count()
                    >= p.limit
        {
            return Err(AudioError::Throttled);
        }
        let slot = self
            .reservations
            .iter()
            .position(Option::is_none)
            .ok_or(AudioError::VoiceLimit)?;
        let source = e.clip.clone();
        self.generation += 1;
        let id = VoiceId {
            slot,
            generation: self.generation,
            engine: self.engine,
        };
        self.status.position[slot].store(0, Relaxed);
        self.send(Command::Play(id, source, p))?;
        self.catalog[clip.slot].as_mut().unwrap().last = Some(at);
        self.reservations[slot] = Some(Reservation {
            voice: id,
            clip,
            play: p,
        });
        Ok(id)
    }
    /// Reclaim a completed voice slot and its clip reference on the control thread.
    pub fn poll(&mut self) -> Option<AudioEvent> {
        let (e, _clip) = self.done.pop().ok()?;
        self.reservations[e.id.slot] = None;
        Some(e)
    }
    /// Accepted playback parameters including edits queued for the next render.
    pub fn voices(&self) -> impl Iterator<Item = (VoiceId, ClipId, Play)> + '_ {
        self.reservations
            .iter()
            .flatten()
            .map(|r| (r.voice, r.clip, r.play))
    }
    fn reservation(&self, id: VoiceId) -> Result<&Reservation> {
        self.reservations
            .get(id.slot)
            .and_then(Option::as_ref)
            .filter(|r| r.voice == id)
            .ok_or(AudioError::StaleVoice)
    }
    pub fn position(&self, id: VoiceId) -> Result<u64> {
        self.reservation(id)?;
        Ok(self.status.position[id.slot].load(Relaxed))
    }
    fn edit(&mut self, id: VoiceId, e: Edit) -> Result<()> {
        if !e.valid() {
            return Err(AudioError::Invalid);
        }
        let mut reservation = *self.reservation(id)?;
        if let Edit::Seek(frame) = e
            && frame >= self.entry(reservation.clip)?.clip.frames()
        {
            return Err(AudioError::Invalid);
        }
        // Commit the observable parameters only after the renderer owns the command.
        self.send(Command::Voice(id, e))?;
        e.update_parameters(&mut reservation.play);
        self.reservations[id.slot] = Some(reservation);
        Ok(())
    }
    pub fn stop_at(&mut self, id: VoiceId, frame: u64, fade: u32) -> Result<()> {
        self.edit(id, Edit::StopAt(frame, fade))
    }
    pub fn stop(&mut self, id: VoiceId, fade: u32) -> Result<()> {
        self.edit(id, Edit::Stop(fade))
    }
    pub fn pause(&mut self, id: VoiceId, paused: bool) -> Result<()> {
        self.edit(id, Edit::Pause(paused))
    }
    pub fn seek(&mut self, id: VoiceId, frame: u64) -> Result<()> {
        self.edit(id, Edit::Seek(frame))
    }
    pub fn gain(&mut self, id: VoiceId, gain: f32, fade: u32) -> Result<()> {
        self.edit(id, Edit::Gain(gain, fade))
    }
    pub fn rate(&mut self, id: VoiceId, speed: f32, semitones: f32) -> Result<()> {
        self.edit(id, Edit::Rate(speed, semitones))
    }
    pub fn pan(&mut self, id: VoiceId, pan: f32) -> Result<()> {
        self.edit(id, Edit::Pan(pan))
    }
    pub fn crossfade(
        &mut self,
        old: VoiceId,
        clip: ClipId,
        mut p: Play,
        frames: u32,
    ) -> Result<VoiceId> {
        self.reservation(old)?;
        if self.commands.slots() < 2 {
            return Err(AudioError::QueueFull);
        }
        p.fade_in = frames;
        let new = self.play(clip, p)?;
        self.stop_at(old, p.at, frames)?;
        Ok(new)
    }
    /// Starts may be dropped when the notification queue is full. See AudioStats.
    pub fn poll_start(&mut self) -> Option<StartNotice> {
        self.started.pop().ok()
    }
    pub fn listener(&mut self, l: AudioListener) -> Result<()> {
        if !l.valid() {
            return Err(AudioError::Invalid);
        }
        self.send(Command::Listener(l))
    }
    pub fn emitter(&mut self, id: VoiceId, x: AudioEmitter) -> Result<()> {
        self.edit(id, Edit::Move(x))
    }
    pub fn stop_owner(&mut self, owner: u64, fade: u32) -> Result<()> {
        self.send(Command::Owner(owner, fade))
    }
    pub fn pause_game(&mut self, paused: bool) -> Result<()> {
        self.send(Command::Pause(paused))
    }
    pub fn meter(&self, id: BusId) -> Option<f32> {
        self.status
            .peaks
            .get(id.0)
            .map(|v| f32::from_bits(v.load(Relaxed) as u32))
    }
    pub fn snapshot(&mut self, mix: &MixSnapshot, fade: u32) -> Result<()> {
        let gains = mix.gains(&self.parents)?;
        self.send(Command::Snapshot(gains, fade))
    }
    pub fn set_bus(&mut self, id: BusId, gain: f32, fade: u32) -> Result<()> {
        if id.0 >= self.parents.len() || !config::GAIN.contains(&gain) {
            return Err(AudioError::Invalid);
        }
        self.send(Command::Bus(id, gain, fade))
    }

    pub fn latency_frames(&self) -> u64 {
        self.status.latency.load(Relaxed)
    }
    #[cfg(feature = "metrics")]
    pub fn report(&self) -> serde_json::Value {
        use serde_json::json;
        let voices = self.voices().map(|(id, clip, p)| json!({
            "id":id, "clip":clip, "owner":p.owner, "priority":p.priority,
            "bus":p.bus, "position":p.emitter.pose.translation, "frame":self.position(id).ok(),
            "gain":p.gain, "pan":p.pan, "speed":p.speed, "semitones":p.semitones,
            "obstruction":p.emitter.obstruction, "binaural":p.emitter.binaural,
        })).collect::<Vec<_>>();
        let peaks = (0..self.parents.len())
            .map(|i| self.meter(BusId(i)))
            .collect::<Vec<_>>();
        json!({
            "stats":self.stats(), "voices":voices, "peaks":peaks,
            "latency_frames":self.latency_frames(),
            "callback_ns":self.status.callback_ns.load(Relaxed),
            "max_callback_ns":self.status.max_callback_ns.load(Relaxed),
            "callbacks":self.status.callbacks.load(Relaxed),
            "total_callback_ns":self.status.total_callback_ns.load(Relaxed),
            "late":self.status.late.load(Relaxed), "commands_free":self.commands.slots()
        })
    }
}
