//! Exclusive virtual devices for development and CPU tests. All times are
//! one-based simulation input ticks, independent of presentation attempts.
use crate::{Axis, Button, DeviceInput, PadState, PointerPhase, Wheel, devices::finite};
use sashiko_math::Vec2;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, num::NonZeroU32};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event<A> {
    Key {
        key: u16,
        down: bool,
    },
    Mouse {
        button: u16,
        down: bool,
    },
    Cursor {
        position: Vec2,
    },
    Motion {
        delta: Vec2,
    },
    Wheel {
        lines: Vec2,
        pixels: Vec2,
    },
    /// Full snapshot. None disconnects the controller.
    Gamepad {
        state: Option<PadState>,
    },
    Action {
        action: A,
        down: bool,
    },
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timed<A> {
    pub tick: u64,
    pub event: Event<A>,
}

/// Device events, including their order within a tick. Replay with the same
/// initial game state, bindings and settings. Idle ticks are significant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tape<A> {
    pub version: u32,
    pub hz: NonZeroU32,
    pub ticks: u64,
    pub events: Vec<Timed<A>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    PastTick,
    Capacity,
    InvalidValue,
    UnknownAction,
    Busy,
    NotRecording,
    InvalidTape,
}

/// Allocate once at setup. This owns a separate device state so polling a
/// real controller cannot perturb a test. Use instead of the live input source.
pub struct VirtualInput<A> {
    devices: DeviceInput<A>,
    tick: u64,
    hz: NonZeroU32,
    limit: usize,
    pending: VecDeque<Timed<A>>,
    recording: Option<Tape<A>>,
    upload: Option<Tape<A>>,
    playing_until: Option<u64>,
    reset_before_sample: bool,
}

impl<A: Eq + Copy> VirtualInput<A> {
    pub fn new(devices: DeviceInput<A>, hz: NonZeroU32, capacity: usize) -> Self {
        let mut devices = devices;
        devices.reset_virtual();
        Self {
            devices,
            hz,
            limit: capacity,
            tick: 0,
            pending: VecDeque::with_capacity(capacity),
            recording: None,
            upload: None,
            playing_until: None,
            reset_before_sample: false,
        }
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn bindings(&self) -> impl Iterator<Item = (Button, A)> + '_ {
        self.devices.bindings()
    }
    pub fn axes(&self) -> &[(Axis, A)] {
        self.devices.axes()
    }
    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }
    pub fn playing_until(&self) -> Option<u64> {
        self.playing_until
    }

    fn validate(&self, event: Event<A>) -> Result<(), InputError> {
        use Event::*;
        let valid = match event {
            Action { action, .. } if !self.bindings().any(|(_, a)| a == action) => {
                return Err(InputError::UnknownAction);
            }
            Cursor { position } => finite(position),
            Motion { delta } => finite(delta),
            Wheel { lines, pixels } => finite(lines) && finite(pixels),
            Gamepad { state: Some(p) } => {
                p.left
                    .to_array()
                    .into_iter()
                    .chain(p.right.to_array())
                    .all(|v| (-1.0..=1.0).contains(&v))
                    && p.triggers.into_iter().all(|v| (0.0..=1.0).contains(&v))
            }
            _ => true,
        };
        if valid {
            Ok(())
        } else {
            Err(InputError::InvalidValue)
        }
    }

    /// Equal timestamps are stable. Reserve recording space when accepting
    /// the event so that consuming a tick can never produce a partial tape.
    pub fn schedule(&mut self, tick: u64, event: Event<A>) -> Result<(), InputError> {
        if self.playing_until.is_some() || self.upload.is_some() {
            return Err(InputError::Busy);
        }
        if tick <= self.tick {
            return Err(InputError::PastTick);
        }
        if self.pending.len() + self.recording.as_ref().map_or(0, |r| r.events.len()) >= self.limit
        {
            return Err(InputError::Capacity);
        }
        self.validate(event)?;
        let at = self.pending.partition_point(|e| e.tick <= tick);
        self.pending.insert(at, Timed { tick, event });
        Ok(())
    }

    /// Cancel playback and any future events. During recording the reset
    /// must itself be replayable, so reserve it for the next input boundary.
    pub fn reset(&mut self) -> Result<(), InputError> {
        if self
            .recording
            .as_ref()
            .is_some_and(|r| r.events.len() == self.limit)
        {
            return Err(InputError::Capacity);
        }
        self.playing_until = None;
        self.upload = None;
        self.pending.clear();
        self.devices.reset_virtual();
        self.reset_before_sample = !self.recording();
        if self.recording() {
            self.schedule(self.tick + 1, Event::Reset)?;
        }
        Ok(())
    }

    /// Start from neutral device state at an explicit setup boundary.
    pub fn record(&mut self) -> Result<(), InputError> {
        if self.recording()
            || self.playing_until.is_some()
            || self.upload.is_some()
            || !self.pending.is_empty()
        {
            return Err(InputError::Busy);
        }
        self.devices.reset_virtual();
        self.reset_before_sample = self.tick > 0;
        self.recording = Some(Tape {
            version: 1,
            hz: self.hz,
            ticks: 0,
            events: Vec::with_capacity(self.limit),
        });
        Ok(())
    }

    /// Export only committed ticks. Future events remain scheduled.
    pub fn stop(&mut self) -> Result<Tape<A>, InputError> {
        self.recording.take().ok_or(InputError::NotRecording)
    }

    /// Stage large tapes without relaxing the transport's message limit.
    /// Offset counts events, not ticks. Validate the entire sequence only
    /// when committing the final part. Reset aborts an interrupted upload.
    pub fn replay_chunk(
        &mut self,
        offset: usize,
        part: Tape<A>,
        more: bool,
    ) -> Result<(), InputError> {
        if self.recording() || self.playing_until.is_some() || !self.pending.is_empty() {
            return Err(InputError::Busy);
        }
        if offset == 0 && !more {
            return self.replay(&part);
        }
        if part.events.is_empty() || self.upload.as_ref().map_or(0, |u| u.events.len()) != offset {
            return Err(InputError::InvalidTape);
        }
        if part.events.len() > self.limit - offset {
            return Err(InputError::Capacity);
        }
        if part.hz != self.hz || part.version != 1 {
            return Err(InputError::InvalidTape);
        }
        let upload = self.upload.get_or_insert_with(|| Tape {
            hz: self.hz,
            version: 1,
            ticks: part.ticks,
            events: Vec::with_capacity(self.limit),
        });
        if part.ticks != upload.ticks {
            return Err(InputError::InvalidTape);
        }
        upload.events.extend(part.events);
        if more {
            return Ok(());
        }
        let tape = self.upload.take().unwrap();
        self.replay(&tape)
    }

    /// Validate the entire tape before replacing device state. Timings on
    /// disk are relative to the beginning of the recording.
    pub fn replay(&mut self, tape: &Tape<A>) -> Result<(), InputError> {
        if self.recording()
            || self.playing_until.is_some()
            || self.upload.is_some()
            || !self.pending.is_empty()
        {
            return Err(InputError::Busy);
        }
        let end = self
            .tick
            .checked_add(tape.ticks)
            .ok_or(InputError::InvalidTape)?;
        if tape.version != 1 || tape.hz != self.hz {
            return Err(InputError::InvalidTape);
        }
        if tape.events.len() > self.limit {
            return Err(InputError::Capacity);
        }
        let mut earliest = 1;
        for &Timed { tick, event } in &tape.events {
            if tick < earliest || tick > tape.ticks {
                return Err(InputError::InvalidTape);
            }
            self.validate(event)?;
            earliest = tick;
        }
        self.devices.reset_virtual();
        self.reset_before_sample = self.tick > 0;
        self.playing_until = (tape.ticks > 0).then_some(end);
        for &Timed { tick, event } in &tape.events {
            self.pending.push_back(Timed {
                tick: self.tick + tick,
                event,
            });
        }
        Ok(())
    }

    /// Call once per accepted input tick with the same read-only sampling
    /// function as the real host. Presentation retries reuse its result.
    pub fn advance<T>(&mut self, sample: impl FnOnce(&DeviceInput<A>) -> T) -> T {
        self.advance_observed(|_| {}, sample)
    }

    /// Observe the events consumed by this sample, including device resets
    /// between recordings. Future or canceled events are never reported.
    pub fn advance_observed<T>(
        &mut self,
        mut observe: impl FnMut(Event<A>),
        sample: impl FnOnce(&DeviceInput<A>) -> T,
    ) -> T {
        self.tick = self.tick.checked_add(1).expect("input tick overflow");
        if std::mem::take(&mut self.reset_before_sample) {
            observe(Event::Reset);
        }
        if let Some(tape) = &mut self.recording {
            tape.ticks += 1;
        }
        while self.pending.front().is_some_and(|e| e.tick == self.tick) {
            let Timed { event, .. } = self.pending.pop_front().unwrap();
            if let Some(tape) = &mut self.recording {
                tape.events.push(Timed {
                    tick: tape.ticks,
                    event,
                });
            }
            observe(event);
            let d = &mut self.devices;
            match event {
                Event::Key { key, down } => d.button(Button::Key(key), down),
                Event::Mouse { button, down } => d.mouse(if down {
                    PointerPhase::Down(button)
                } else {
                    PointerPhase::Up(button)
                }),
                Event::Cursor { position } => d.mouse(PointerPhase::Move(position)),
                Event::Motion { delta } => d.mouse_motion(delta),
                Event::Wheel { lines, pixels } => d.scroll(Wheel { lines, pixels }),
                Event::Gamepad { state } => d.gamepad(state),
                Event::Action { action, down } => d.direct(action, down),
                Event::Reset => d.reset_virtual(),
            }
        }
        let result = self.devices.sample(sample);
        if self.playing_until == Some(self.tick) {
            self.devices.reset_virtual();
            self.playing_until = None;
            self.reset_before_sample = true;
        }
        result
    }
}
