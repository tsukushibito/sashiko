//! One playback cursor and its per-voice signal state.
use crate::{
    AudioClip, AudioEvent, AudioListener, BusId, End, Frame, Play, RATE, Space, StartNotice,
    VoiceId,
    command::{Edit, Return},
    mix::Ramp,
    spatial::{Spatial, hrtf::Filter},
    status::Status,
    stretch::Stretch,
};
use rtrb::Producer;
use std::sync::{Arc, atomic::Ordering::Relaxed};

pub(super) struct Voice {
    pub(super) id: VoiceId,
    clip: Arc<AudioClip>,
    pub(super) p: Play,
    cursor: f64,
    paused: bool,
    stopping: bool,
    gain: Ramp,
    end_at: Option<(u64, u32)>,
    finished_at: Option<u64>,
    failed: bool,
    binaural: bool,
    started: bool,
    spatial: Spatial,
    speed: f64,
    pitch: f64,
    balance: Frame,
    low: Frame,
    stretch: Stretch,
    last: Frame,
    virtualized: bool,
}
impl Voice {
    pub(super) fn new(id: VoiceId, clip: Arc<AudioClip>, p: Play) -> Self {
        let mut gain = Ramp::new(0.);
        gain.to(p.gain, p.fade_in);
        Self {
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
        }
    }

    pub(super) fn stop(&mut self, n: u32) {
        self.stopping = true;
        self.gain
            .to(0., if self.started && !self.paused { n } else { 0 })
    }
    pub(super) fn edit(&mut self, e: Edit) {
        e.update_parameters(&mut self.p);
        match e {
            Edit::Move(_) | Edit::Pan(_) => {}
            Edit::Rate(..) => self.stretch = Default::default(),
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
        }
    }

    /// Apply source failure and scheduled stops before ranking this block.
    pub(super) fn prepare(
        &mut self,
        start: u64,
        frames: usize,
        paused: bool,
        listener: AudioListener,
    ) -> bool {
        if self
            .clip
            .cache
            .as_ref()
            .is_some_and(|cache| cache.failed.load(Relaxed))
        {
            self.failed = true;
            self.stop(0);
        }
        if self.stopping && self.gain.remaining == 0 {
            self.finished_at = Some(start);
            return false;
        }
        let held = self.paused || paused && self.p.bus != BusId::UI || self.p.at > start;
        if held
            && let Some((frame, _)) = self.end_at
            && frame < start + frames as u64
        {
            self.stop(0);
            self.finished_at = Some(frame.max(start));
            return false;
        }
        self.spatial = self.p.emitter.relative(listener);
        self.p.at <= start && (!held || self.stopping)
    }

    pub(super) fn fading_to_silence(&self) -> bool {
        self.spatial.volume == 0. || self.gain.end == 0.
    }

    pub(super) fn silent(&self) -> bool {
        self.spatial.volume == 0. || self.gain.now == 0. && self.gain.end == 0.
    }

    pub(super) fn wants_hrtf(&self) -> bool {
        self.p.emitter.binaural && !matches!(self.p.emitter.space, Space::Flat)
    }

    pub(super) fn assign(
        &mut self,
        audible: bool,
        muted: bool,
        binaural: bool,
        filter: &mut Filter,
        tail: &mut Frame,
    ) {
        if !audible && !self.virtualized && !muted {
            for (dst, x) in tail.iter_mut().zip(self.last) {
                *dst += x;
            }
        }
        if self.virtualized && audible {
            self.stretch = Default::default();
        }
        if binaural {
            if !self.binaural {
                filter.reset();
            }
            filter.aim(self.spatial.dir);
        }
        self.binaural = binaural;
        self.virtualized = !audible;
        let step = self.spatial.ratio * f64::from(self.clip.rate) / f64::from(RATE);
        self.speed = step * f64::from(self.p.speed);
        if audible {
            self.pitch = step * 2f64.powf(f64::from(self.p.semitones) / 12.);
            let pan = (self.p.pan + self.spatial.pan).clamp(-1., 1.);
            self.balance = [(1. - pan).min(1.).sqrt(), (1. + pan).min(1.).sqrt()];
        }
    }

    /// Only stable virtual loops can skip per-sample fades, stops and start notices.
    pub(super) fn advance_virtual_loop(&mut self, frames: usize) -> bool {
        if !self.virtualized
            || !self.started
            || !self.p.looping
            || self.end_at.is_some()
            || self.gain.remaining != 0
        {
            return false;
        }
        self.advance(frames as f64 * self.speed);
        true
    }

    fn advance(&mut self, step: f64) {
        self.cursor += step;
        if self.p.looping {
            let [a, b] = self.clip.bounds(true);
            if self.cursor >= b as f64 {
                self.cursor = a as f64 + (self.cursor - a as f64) % (b - a) as f64;
                self.stretch = Default::default();
            }
        }
    }

    pub(super) fn position(&self) -> u64 {
        self.cursor as u64
    }

    pub(super) fn finished(&self) -> bool {
        self.stopping && self.gain.remaining == 0 || self.cursor >= self.clip.frames() as f64
    }

    pub(super) fn completion(self, clock: u64) -> Return {
        let reason = if self.failed {
            End::StreamError
        } else if self.stopping {
            End::Stopped
        } else {
            End::Finished
        };
        (
            AudioEvent {
                id: self.id,
                owner: self.p.owner,
                reason,
                frame: self.finished_at.unwrap_or(clock),
            },
            self.clip,
        )
    }

    #[inline]
    fn signal(&mut self, gain: f32, filters: &mut [Filter]) -> Option<Frame> {
        let mut sample = self.stretch.next(
            &self.clip,
            self.cursor,
            self.speed,
            self.pitch,
            self.p.looping,
        )?;
        if !matches!(self.p.emitter.space, Space::Flat) {
            sample = [(sample[0] + sample[1]) * 0.5; 2];
        }
        let coeff = 1. - 0.96 * self.p.emitter.obstruction;
        for (low, x) in self.low.iter_mut().zip(&mut sample) {
            *low += (*x - *low) * coeff;
            *x = *low;
        }
        Some(if self.binaural {
            filters[self.id.slot].apply(sample[0]).map(|s| s * gain)
        } else {
            [
                sample[0] * gain * self.balance[0],
                sample[1] * gain * self.balance[1],
            ]
        })
    }

    #[inline]
    pub(super) fn sample(
        &mut self,
        clock: u64,
        filters: &mut [Filter],
        notify: &mut Producer<StartNotice>,
        status: &Status,
    ) -> Option<Frame> {
        if let Some((frame, n)) = self.end_at
            && clock >= frame
        {
            self.stop(n);
            self.end_at = None;
        }
        if self.finished() {
            self.finished_at.get_or_insert(clock);
            return None;
        }
        if !self.started {
            let notice = StartNotice {
                id: self.id,
                owner: self.p.owner,
                subtitle: self.p.subtitle,
                kind: self.p.kind,
                position: self.p.emitter.pose.translation,
                frame: clock,
            };
            if notify.push(notice).is_err() {
                status.missed_starts.fetch_add(1, Relaxed);
            }
            self.started = true;
        }
        let gain = self.gain.tick() * self.spatial.volume;
        if !self.virtualized {
            let Some(sample) = self.signal(gain, filters) else {
                status.underruns.fetch_add(1, Relaxed);
                self.stretch = Default::default();
                return None;
            };
            self.last = sample;
        }
        self.advance(self.speed);
        (!self.virtualized).then_some(self.last)
    }
}
