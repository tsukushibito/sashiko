use super::*;
struct Entry {
    clip: Arc<AudioClip>,
    id: ClipId,
    last: Option<u64>,
}
pub struct AudioController {
    parents: Vec<Option<BusId>>,
    started: Consumer<StartNotice>,
    commands: Producer<Command>,
    done: Consumer<Return>,
    status: Arc<Status>,
    config: AudioConfig,
    catalog: Vec<Option<Entry>>,
    reservations: Vec<Option<(VoiceId, ClipId, Play)>>,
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
        let mixer = mix::Mixer::build(graph)?;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if !(1..=16384).contains(&config.logical)
            || !(1..=config.logical).contains(&config.voices)
            || !(1..=65536).contains(&config.clips)
            || !(1..=65536).contains(&config.commands)
        {
            return Err(AudioError::Invalid);
        }
        let (tx, rx) = RingBuffer::new(config.commands);
        // Exactly one return per reservation. A slot stays reserved until its return is consumed.
        let (done, events) = RingBuffer::new(config.logical);
        let status = Arc::new(Status {
            peaks: (0..graph.0.len()).map(|_| AtomicU64::new(0)).collect(),
            position: (0..config.logical).map(|_| AtomicU64::new(0)).collect(),
            ..Default::default()
        });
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
    /// Retire only after every pending command, playback and completion has released this generation.
    pub fn unload(&mut self, id: ClipId) -> Result<()> {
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
        if !p.emitter.valid()
            || !(0.5..=2.).contains(&p.speed)
            || !(-12.0..=12.).contains(&p.semitones)
            || p.bus.0 >= self.parents.len()
            || !(-1.0..=1.0).contains(&p.pan)
            || !(0.0..=16.0).contains(&p.gain)
        {
            return Err(AudioError::Invalid);
        }
        let at = p.at.max(self.clock());
        // Independent cursors need independent seek windows. A second instance must
        // prepare a separate streamer rather than silently thrashing the first.
        if e.clip.cache.is_some() && self.reservations.iter().flatten().any(|r| r.1 == clip) {
            return Err(AudioError::StreamBusy);
        }
        if e.last.is_some_and(|t| at.saturating_sub(t) < p.interval)
            || p.limit != 0
                && self
                    .reservations
                    .iter()
                    .flatten()
                    .filter(|r| r.1 == clip)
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
        self.reservations[slot] = Some((id, clip, p));
        Ok(id)
    }
    pub fn poll(&mut self) -> Option<AudioEvent> {
        let (e, _clip) = self.done.pop().ok()?;
        self.reservations[e.id.slot] = None;
        Some(e)
    }
    pub fn voices(&self) -> impl Iterator<Item = (VoiceId, ClipId, Play)> + '_ {
        self.reservations.iter().flatten().copied()
    }
    fn check(&self, id: VoiceId) -> Result<ClipId> {
        self.reservations
            .get(id.slot)
            .and_then(|v| *v)
            .filter(|r| r.0 == id)
            .map(|r| r.1)
            .ok_or(AudioError::StaleVoice)
    }
    pub fn position(&self, id: VoiceId) -> Result<u64> {
        self.check(id)?;
        Ok(self.status.position[id.slot].load(Relaxed))
    }
    fn edit(&mut self, id: VoiceId, e: Edit) -> Result<()> {
        self.check(id)?;
        self.send(Command::Voice(id, e))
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
        if frame >= self.entry(self.check(id)?)?.clip.frames() {
            return Err(AudioError::Invalid);
        }
        self.edit(id, Edit::Seek(frame))
    }
    pub fn gain(&mut self, id: VoiceId, gain: f32, fade: u32) -> Result<()> {
        if !(0.0..=16.0).contains(&gain) {
            return Err(AudioError::Invalid);
        }
        self.edit(id, Edit::Gain(gain, fade))?;
        self.reservations[id.slot].as_mut().unwrap().2.gain = gain;
        Ok(())
    }
    pub fn rate(&mut self, id: VoiceId, speed: f32, semitones: f32) -> Result<()> {
        if !(0.5..=2.).contains(&speed) || !(-12.0..=12.).contains(&semitones) {
            return Err(AudioError::Invalid);
        }
        self.edit(id, Edit::Rate(speed, semitones))?;
        let play = &mut self.reservations[id.slot].as_mut().unwrap().2;
        play.speed = speed;
        play.semitones = semitones;
        Ok(())
    }
    pub fn pan(&mut self, id: VoiceId, pan: f32) -> Result<()> {
        if !(-1.0..=1.0).contains(&pan) {
            return Err(AudioError::Invalid);
        }
        self.edit(id, Edit::Pan(pan))?;
        self.reservations[id.slot].as_mut().unwrap().2.pan = pan;
        Ok(())
    }
    pub fn crossfade(
        &mut self,
        old: VoiceId,
        clip: ClipId,
        mut p: Play,
        frames: u32,
    ) -> Result<VoiceId> {
        self.check(old)?;
        if self.commands.slots() < 2 {
            return Err(AudioError::QueueFull);
        }
        p.fade_in = frames;
        let new = self.play(clip, p)?;
        self.stop_at(old, p.at, frames)?;
        Ok(new)
    }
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
        if !x.valid() {
            return Err(AudioError::Invalid);
        }
        self.edit(id, Edit::Move(x))?;
        self.reservations[id.slot].as_mut().unwrap().2.emitter = x;
        Ok(())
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
        let count = self.parents.len();
        if mix.0.len() != count || mix.0.iter().any(|v| !(-96.0..=24.).contains(&v.db)) {
            return Err(AudioError::Invalid);
        }
        let mut live = [!mix.0.iter().any(|l| l.solo); mix::MAX];
        for i in 0..count {
            let mut node = Some(BusId(i));
            while let Some(BusId(j)) = node {
                if mix.0[i].solo {
                    live[j] = true
                }
                if mix.0[j].solo {
                    live[i] = true
                }
                node = self.parents[j];
            }
        }
        let mut gains = [0.; mix::MAX];
        for (i, v) in mix.0.iter().enumerate() {
            if live[i] && !v.mute {
                gains[i] = 10f32.powf(v.db / 20.)
            }
        }
        self.send(Command::Snapshot(gains, fade))
    }
    pub fn set_bus(&mut self, id: BusId, gain: f32, fade: u32) -> Result<()> {
        if id.0 >= self.parents.len() || !(0.0..=16.0).contains(&gain) {
            return Err(AudioError::Invalid);
        }
        self.send(Command::Bus(id, gain, fade))
    }
}
impl AudioController {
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
