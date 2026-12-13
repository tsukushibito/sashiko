//! Owns the mix clock and all resources needed on the audio thread.
mod priority;
mod voice;

use crate::{
    AudioConfig, AudioListener, Frame, StartNotice,
    command::{Command, Return},
    mix::{self, Mixer},
    spatial::hrtf::Filter,
    status::Status,
};
use rtrb::{Consumer, Producer};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use voice::Voice;

pub struct AudioRenderer {
    listener: AudioListener,
    notify: Producer<StartNotice>,
    config: AudioConfig,
    commands: Consumer<Command>,
    done: Producer<Return>,
    pub(crate) status: Arc<Status>,
    filters: Vec<Filter>,
    voices: Vec<Voice>,
    order: Vec<usize>,
    clock: u64,
    paused: bool,
    mixer: Mixer,
    tail: Frame,
}
impl AudioRenderer {
    pub(crate) fn new(
        config: AudioConfig,
        commands: Consumer<Command>,
        done: Producer<Return>,
        status: Arc<Status>,
        notify: Producer<StartNotice>,
        mixer: Mixer,
    ) -> Self {
        Self {
            listener: Default::default(),
            notify,
            filters: (0..config.logical).map(|_| Filter::new()).collect(),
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
                Command::Play(id, clip, p) => self.voices.push(Voice::new(id, clip, p)),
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

    fn prepare_block(&mut self, frames: usize) {
        self.order.clear();
        for (i, voice) in self.voices.iter_mut().enumerate() {
            if voice.prepare(self.clock, frames, self.paused, self.listener) {
                self.order.push(i);
            }
        }
        let physical = priority::assign(
            &mut self.voices,
            &mut self.order,
            self.config,
            &self.mixer.gains,
            &mut self.filters,
            &mut self.tail,
        );
        self.status.physical.store(physical as u64, Relaxed);
        self.order
            .retain(|&i| !self.voices[i].advance_virtual_loop(frames));
    }

    fn mix_frame(&mut self) -> Frame {
        let mut sums = [[0.; 2]; mix::MAX];
        sums[0] = self.tail;
        self.tail = self
            .tail
            .map(|x| if x.abs() < 1e-6 { 0. } else { x * 0.94 });
        for &i in &self.order {
            let voice = &mut self.voices[i];
            if let Some(frame) = voice.sample(
                self.clock,
                &mut self.filters,
                &mut self.notify,
                &self.status,
            ) {
                for (dst, x) in sums[voice.p.bus.0].iter_mut().zip(frame) {
                    *dst += x;
                }
            }
        }
        self.mixer.process(&mut sums)
    }

    fn finish_block(&mut self) {
        let mut i = 0;
        while i < self.voices.len() {
            let voice = &self.voices[i];
            self.status.position[voice.id.slot].store(voice.position(), Relaxed);
            if voice.finished() {
                // A slot cannot be reused until the controller consumes its only return.
                let ended = self.voices.swap_remove(i).completion(self.clock);
                if self.done.push(ended).is_err() {
                    unreachable!("completion capacity invariant")
                }
            } else {
                i += 1;
            }
        }
        for (meter, peak) in self.status.peaks.iter().zip(self.mixer.peaks) {
            meter.store(u64::from(peak.to_bits()), Relaxed)
        }
        self.status.active.store(self.voices.len() as u64, Relaxed);
        self.status.clock.store(self.clock, Relaxed);
    }

    fn block(&mut self, out: &mut [Frame]) {
        self.prepare_block(out.len());
        for dst in out {
            *dst = self.mix_frame();
            self.clock += 1;
        }
        self.finish_block();
    }

    /// Render exactly the requested output, splitting at scheduled starts.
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
