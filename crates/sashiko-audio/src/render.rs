use super::*;
struct Voice {
    id: VoiceId,
    clip: Arc<AudioClip>,
    p: Play,
    cursor: f64,
    paused: bool,
    stopping: bool,
    gain: Ramp,
    end_at: Option<(u64, u32)>,
    finished_at: Option<u64>,
    failed: bool,
    binaural: bool,
    started: bool,
    spatial: scene::Spatial,
    speed: f64,
    pitch: f64,
    balance: Frame,
    low: Frame,
    stretch: stretch::Stretch,
    last: Frame,
    virtualized: bool,
}
impl Voice {
    fn stop(&mut self, n: u32) {
        self.stopping = true;
        self.gain
            .to(0., if self.started && !self.paused { n } else { 0 })
    }
    fn edit(&mut self, e: Edit) {
        match e {
            Edit::Move(x) => self.p.emitter = x,
            Edit::Rate(s, p) => {
                self.p.speed = s;
                self.p.semitones = p;
                self.stretch = Default::default()
            }
            Edit::Seek(n) => {
                self.cursor = n as f64;
                self.stretch = Default::default()
            }
            Edit::StopAt(t, n) => self.end_at = Some((t, n)),
            Edit::Stop(n) => self.stop(n),
            Edit::Pause(b) => self.paused = b,
            Edit::Gain(g, n) => {
                if !self.stopping {
                    self.gain.to(g, n)
                }
            }
            Edit::Pan(p) => self.p.pan = p,
        }
    }
}
pub struct AudioRenderer {
    listener: AudioListener,
    notify: Producer<StartNotice>,
    config: AudioConfig,
    commands: Consumer<Command>,
    done: Producer<Return>,
    pub(crate) status: Arc<Status>,
    filters: Vec<hrtf::Filter>,
    voices: Vec<Voice>,
    order: Vec<usize>,
    clock: u64,
    paused: bool,
    mixer: mix::Mixer,
    tail: Frame,
}
impl AudioRenderer {
    pub(crate) fn new(
        config: AudioConfig,
        commands: Consumer<Command>,
        done: Producer<Return>,
        status: Arc<Status>,
        notify: Producer<StartNotice>,
        mixer: mix::Mixer,
    ) -> Self {
        Self {
            listener: Default::default(),
            notify,
            filters: (0..config.logical).map(|_| hrtf::Filter::new()).collect(),
            config,
            commands,
            done,
            status,
            voices: Vec::with_capacity(config.logical),
            order: Vec::with_capacity(config.logical),
            clock: 0,
            paused: false,
            mixer,
            tail: [0.; 2],
        }
    }
    fn drain(&mut self) {
        for _ in 0..self.commands.slots() {
            let Ok(c) = self.commands.pop() else { break };
            match c {
                Command::Play(id, clip, p) => {
                    let mut gain = Ramp::new(0.);
                    gain.to(p.gain, p.fade_in);
                    self.voices.push(Voice {
                        id,
                        clip,
                        p,
                        gain,
                        end_at: None,
                        finished_at: None,
                        failed: false,
                        binaural: false,
                        started: false,
                        spatial: Default::default(),
                        speed: 1.,
                        pitch: 1.,
                        balance: [1.; 2],
                        low: [0.; 2],
                        cursor: 0.,
                        paused: false,
                        stopping: false,
                        stretch: Default::default(),
                        last: [0.; 2],
                        virtualized: true,
                    });
                }
                Command::Voice(id, e) => {
                    if let Some(v) = self.voices.iter_mut().find(|v| v.id == id) {
                        v.edit(e)
                    }
                }
                Command::Owner(o, n) => {
                    for v in &mut self.voices {
                        if v.p.owner == o {
                            v.stop(n)
                        }
                    }
                }
                Command::Snapshot(gains, n) => {
                    for (g, v) in self.mixer.gains.iter_mut().zip(gains) {
                        g.to(v, n)
                    }
                }
                Command::Bus(b, g, n) => self.mixer.gains[b.0].to(g, n),
                Command::Listener(l) => self.listener = l,
                Command::Pause(b) => self.paused = b,
            }
        }
    }
    fn block(&mut self, out: &mut [Frame]) {
        let start = self.clock;
        self.order.clear();
        for (i, v) in self.voices.iter_mut().enumerate() {
            if v.clip
                .cache
                .as_ref()
                .is_some_and(|cache| cache.failed.load(Relaxed))
            {
                v.failed = true;
                v.stop(0);
            }
            if v.stopping && v.gain.remaining == 0 {
                v.finished_at = Some(start);
                continue;
            }
            // A scheduled stop uses device time even while the source cursor is frozen.
            let held = v.paused || self.paused && v.p.bus != BusId::UI || v.p.at > start;
            if held
                && let Some((frame, _)) = v.end_at
                && frame < start + out.len() as u64
            {
                v.stop(0);
                v.finished_at = Some(frame.max(start));
                continue;
            }
            v.spatial = v.p.emitter.relative(self.listener);
            if v.p.at <= start
                && (!v.paused && (!self.paused || v.p.bus == BusId::UI) || v.stopping)
            {
                self.order.push(i)
            }
        }
        let voices = &self.voices;
        // Stable tie breaking without a sorting scratch allocation. Reserve warning channels first.
        self.order.sort_unstable_by_key(|&i| {
            let v = &voices[i];
            (
                v.p.bus != BusId::WARNING,
                std::cmp::Reverse(v.p.priority),
                v.id.generation,
            )
        });
        let reserved = self
            .order
            .iter()
            .take(self.config.warning_reserve.min(self.config.voices))
            .take_while(|&&i| voices[i].p.bus == BusId::WARNING)
            .count();
        self.order[reserved..].sort_unstable_by_key(|&i| {
            let v = &voices[i];
            (
                v.spatial.volume == 0. || v.gain.end == 0. || self.mixer.gains[v.p.bus.0].end == 0.,
                std::cmp::Reverse(v.p.priority),
                v.id.generation,
            )
        });
        let mut physical = 0;
        let mut filters = 0;
        for &i in &self.order {
            let v = &mut self.voices[i];
            let muted =
                self.mixer.gains[v.p.bus.0].now == 0. && self.mixer.gains[v.p.bus.0].end == 0.;
            let silent = v.gain.now == 0. && v.gain.end == 0.;
            let virtualized =
                physical >= self.config.voices || muted || silent || v.spatial.volume == 0.;
            if virtualized && !v.virtualized && !muted {
                for (dst, x) in self.tail.iter_mut().zip(v.last) {
                    *dst += x
                }
            }
            if v.virtualized && !virtualized {
                v.stretch = Default::default()
            }
            let hrtf = !virtualized
                && v.p.emitter.binaural
                && filters < self.config.hrtf_limit
                && !matches!(v.p.emitter.space, Space::Flat);
            if hrtf {
                let filter = &mut self.filters[v.id.slot];
                if !v.binaural {
                    filter.reset()
                }
                filter.aim(v.spatial.dir);
                filters += 1;
            }
            v.binaural = hrtf;
            v.virtualized = virtualized;
            let step = v.spatial.ratio * f64::from(v.clip.rate) / f64::from(RATE);
            v.speed = step * f64::from(v.p.speed);
            if !virtualized {
                v.pitch = step * 2f64.powf(f64::from(v.p.semitones) / 12.);
                let pan = (v.p.pan + v.spatial.pan).clamp(-1., 1.);
                v.balance = [(1. - pan).min(1.).sqrt(), (1. + pan).min(1.).sqrt()];
            }
            physical += usize::from(!virtualized);
        }
        self.status.physical.store(physical as u64, Relaxed);
        // Advance unchanging, inaudible loops once per buffer. Keep fades, stops
        // and initial notifications on the sample clock.
        self.order.retain(|&i| {
            let v = &mut self.voices[i];
            if !v.virtualized
                || !v.started
                || !v.p.looping
                || v.end_at.is_some()
                || v.gain.remaining != 0
            {
                return true;
            }
            v.cursor += out.len() as f64 * v.speed;
            let [a, b] = v.clip.bounds(true);
            if v.cursor >= b as f64 {
                v.cursor = a as f64 + (v.cursor - a as f64) % (b - a) as f64
            }
            false
        });
        for dst in out {
            let mut sums = [[0.; 2]; mix::MAX];
            sums[0] = self.tail;
            self.tail = self
                .tail
                .map(|x| if x.abs() < 1e-6 { 0. } else { x * 0.94 });
            for &i in &self.order {
                let v = &mut self.voices[i];
                if let Some((frame, n)) = v.end_at
                    && self.clock >= frame
                {
                    v.stop(n);
                    v.end_at = None
                }
                if v.stopping && v.gain.remaining == 0 || v.cursor >= v.clip.frames() as f64 {
                    v.finished_at.get_or_insert(self.clock);
                    continue;
                }
                if !v.started {
                    let notice = StartNotice {
                        id: v.id,
                        owner: v.p.owner,
                        subtitle: v.p.subtitle,
                        kind: v.p.kind,
                        position: v.p.emitter.pose.translation,
                        frame: self.clock,
                    };
                    if self.notify.push(notice).is_err() {
                        self.status.missed_starts.fetch_add(1, Relaxed);
                    }
                    v.started = true;
                }
                let gain = v.gain.tick() * v.spatial.volume;
                if !v.virtualized {
                    let Some(mut a) =
                        v.stretch
                            .next(&v.clip, v.cursor, v.speed, v.pitch, v.p.looping)
                    else {
                        self.status.underruns.fetch_add(1, Relaxed);
                        v.stretch = Default::default();
                        continue;
                    };
                    let g = gain;
                    if !matches!(v.p.emitter.space, Space::Flat) {
                        a = [(a[0] + a[1]) * 0.5; 2]
                    }
                    let coeff = 1. - 0.96 * v.p.emitter.obstruction;
                    for (low, x) in v.low.iter_mut().zip(&mut a) {
                        *low += (*x - *low) * coeff;
                        *x = *low
                    }
                    v.last = if v.binaural {
                        self.filters[v.id.slot].apply(a[0]).map(|s| s * g)
                    } else {
                        [a[0] * g * v.balance[0], a[1] * g * v.balance[1]]
                    };
                    for (dst, x) in sums[v.p.bus.0].iter_mut().zip(v.last) {
                        *dst += x
                    }
                }
                v.cursor += v.speed;
                if v.p.looping {
                    let [a, b] = v.clip.bounds(true);
                    if v.cursor >= b as f64 {
                        v.cursor = a as f64 + (v.cursor - a as f64) % (b - a) as f64;
                        v.stretch = Default::default()
                    }
                }
            }
            *dst = self.mixer.process(&mut sums);
            self.clock += 1;
        }
        let mut i = 0;
        while i < self.voices.len() {
            let v = &self.voices[i];
            self.status.position[v.id.slot].store(v.cursor as u64, Relaxed);
            if v.stopping && v.gain.remaining == 0 || v.cursor >= v.clip.frames() as f64 {
                let v = self.voices.swap_remove(i);
                let e = AudioEvent {
                    id: v.id,
                    owner: v.p.owner,
                    reason: if v.failed {
                        End::StreamError
                    } else if v.stopping {
                        End::Stopped
                    } else {
                        End::Finished
                    },
                    frame: v.finished_at.unwrap_or(self.clock),
                };
                // The control side cannot reuse any slot before consuming its single completion.
                if self.done.push((e, v.clip)).is_err() {
                    unreachable!("completion capacity invariant")
                }
            } else {
                i += 1
            }
        }
        for (meter, peak) in self.status.peaks.iter().zip(self.mixer.peaks) {
            meter.store(u64::from(peak.to_bits()), Relaxed)
        }
        self.status.active.store(self.voices.len() as u64, Relaxed);
        self.status.clock.store(self.clock, Relaxed);
    }
    pub fn render(&mut self, mut out: &mut [Frame]) {
        self.drain();
        while !out.is_empty() {
            let mut n = out.len().min(128);
            for v in &self.voices {
                if v.p.at > self.clock {
                    n = n.min((v.p.at - self.clock).min(128) as usize)
                }
            }
            let (block, rest) = out.split_at_mut(n);
            self.block(block);
            out = rest;
        }
    }
}
