use super::*;
use std::num::NonZeroU64;

/// Displacement in the clip's root coordinate system and initialized event slots.
#[derive(Debug)]
pub struct Advance {
    pub motion: RootMotion,
    pub event_count: usize,
}

#[derive(Clone, Copy)]
struct Track<'a> {
    clip: &'a Clip,
    start: u64,
}

impl Track<'_> {
    fn elapsed(self, tick: u64) -> u64 {
        tick - self.start
    }
    fn motion_end(self, rate: NonZeroU32) -> u64 {
        let timeline = &self.clip.timeline;
        if timeline.root.is_empty() {
            return self.start;
        }
        if timeline.looping {
            return u64::MAX;
        }
        let duration = (timeline.frames as u128 * u128::from(rate.get()))
            .div_ceil(u128::from(timeline.hz.get()));
        self.start
            .saturating_add(u64::try_from(duration).unwrap_or(u64::MAX))
    }
    fn displacement(self, from: u64, to: u64, rate: NonZeroU32) -> RootMotion {
        self.clip
            .timeline
            .displacement(self.elapsed(from), self.elapsed(to), rate)
    }
}

impl ClipTimeline {
    fn event_cursor(&self, tick: u64, rate: NonZeroU32) -> (u128, usize) {
        let frame = self.frame(tick, rate);
        let count = self.frames as u128;
        let (cycles, index) = if self.looping {
            (frame / count, frame % count)
        } else {
            (0, frame.min(count - 1))
        };
        (
            cycles,
            self.markers.partition_point(|e| e.frame <= index as usize),
        )
    }

    // Markers in (from, to], including any complete loops.
    fn event_range(&self, from: u64, to: u64, rate: NonZeroU32) -> (usize, u128) {
        let (first_cycle, first) = self.event_cursor(from, rate);
        let (last_cycle, last) = self.event_cursor(to, rate);
        let markers = &self.markers;
        let cycles = last_cycle - first_cycle;
        let required = if cycles == 0 {
            (last - first) as u128
        } else {
            (cycles - 1)
                .saturating_mul(markers.len() as u128)
                .saturating_add((markers.len() - first) as u128)
                .saturating_add(last as u128)
        };
        (first, required)
    }
    pub fn event_count_at(&self, tick: u64, rate: NonZeroU32) -> u128 {
        self.event_range(tick.saturating_sub(1), tick, rate).1
    }

    /// Visit the markers crossed on this single simulation tick, in asset order.
    pub fn events_at(&self, tick: u64, rate: NonZeroU32) -> impl Iterator<Item = u32> + '_ {
        let (first, mut remaining) = self.event_range(tick.saturating_sub(1), tick, rate);
        let mut markers = self.markers[first..]
            .iter()
            .chain(self.markers.iter().cycle());
        std::iter::from_fn(move || {
            remaining = remaining.checked_sub(1)?;
            markers.next().map(|m| m.id)
        })
    }

    pub fn frames(&self) -> usize {
        self.frames
    }
    pub fn sample_rate(&self) -> NonZeroU32 {
        self.hz
    }
    pub fn is_looping(&self) -> bool {
        self.looping
    }
    pub fn markers(&self) -> &[Marker] {
        &self.markers
    }

    /// Gameplay events and local root motion on (from, to]. Capacity failure preserves output.
    pub fn interval(
        &self,
        from: u64,
        to: u64,
        rate: NonZeroU32,
        events: &mut [u32],
    ) -> Result<Advance, AnimationError> {
        let event_count = self.write_events(from, to, rate, events)?;
        Ok(Advance {
            motion: self.displacement(from, to, rate),
            event_count,
        })
    }

    fn write_events(
        &self,
        from: u64,
        to: u64,
        rate: NonZeroU32,
        events: &mut [u32],
    ) -> Result<usize, AnimationError> {
        if to < from {
            return Err(Invalid("reversed event interval"));
        }
        let (first, required) = self.event_range(from, to, rate);
        if required > events.len() as u128 {
            return Err(AnimationError::EventCapacity { required });
        }
        let count = required as usize;
        for (dest, marker) in events[..count].iter_mut().zip(
            self.markers[first..]
                .iter()
                .chain(self.markers.iter().cycle()),
        ) {
            *dest = marker.id;
        }
        Ok(count)
    }

    pub fn finished_at(&self, tick: u64, rate: NonZeroU32) -> bool {
        !self.looping && self.frame(tick, rate) >= self.frames as u128
    }
}

struct Transition<'a> {
    source: Track<'a>,
    duration: NonZeroU64,
}

/// Monotonic simulation clock. Pose evaluation is independent of event consumption.
pub struct Playback<'a> {
    active: Track<'a>,
    transition: Option<Transition<'a>>,
    tick: u64,
    rate: NonZeroU32,
}
impl<'a> Playback<'a> {
    pub fn new(clip: &'a Clip, rate: NonZeroU32) -> Self {
        Self {
            active: Track { clip, start: 0 },
            transition: None,
            tick: 0,
            rate,
        }
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn is_transitioning(&self) -> bool {
        self.transition.is_some()
    }
    /// The active one-shot has displayed its last frame for its full duration.
    pub fn is_finished(&self) -> bool {
        let timeline = &self.active.clip.timeline;
        timeline.finished_at(self.active.elapsed(self.tick), self.rate)
    }
    /// Begin the target at zero. Finish the current fade before starting another.
    pub fn crossfade(
        &mut self,
        target: &'a Clip,
        duration: NonZeroU64,
    ) -> Result<(), AnimationError> {
        if self.transition.is_some() || !Arc::ptr_eq(&target.skeleton, &self.active.clip.skeleton) {
            return Err(Invalid("incompatible or overlapping crossfade"));
        }
        self.tick
            .checked_add(duration.get())
            .ok_or(Invalid("transition end exceeds simulation clock"))?;
        self.transition = Some(Transition {
            source: self.active,
            duration,
        });
        self.active = Track {
            clip: target,
            start: self.tick,
        };
        Ok(())
    }

    /// Emit markers in (previous tick, tick]. Insufficient space leaves all state and output intact.
    pub fn advance_to(&mut self, tick: u64, events: &mut [u32]) -> Result<Advance, AnimationError> {
        if tick < self.tick {
            return Err(Invalid("playback cannot advance backwards"));
        }
        let target = self.active;
        let timeline = &target.clip.timeline;
        let event_count = timeline.write_events(
            target.elapsed(self.tick),
            target.elapsed(tick),
            self.rate,
            events,
        )?;
        let mut delta;
        if let Some(fade) = &self.transition {
            let fade_end = (target.start + fade.duration.get()).min(tick);
            delta = RootMotion::IDENTITY;
            // Integrate the displacement on each fixed step. Blending absolute
            // positions would make a walk-to-idle transition slide backwards.
            if !(target.clip.timeline.root.is_empty() && fade.source.clip.timeline.root.is_empty())
            {
                let moving_end = target
                    .motion_end(self.rate)
                    .max(fade.source.motion_end(self.rate));
                for step in self.tick..fade_end.min(moving_end) {
                    let weight = (target.elapsed(step) as f64 + 0.5) / fade.duration.get() as f64;
                    let source_step = fade.source.displacement(step, step + 1, self.rate);
                    let target_step = target.displacement(step, step + 1, self.rate);
                    delta = delta.then(source_step.lerp(target_step, weight));
                }
            }
            delta = delta.then(target.displacement(fade_end, tick, self.rate));
            if target.elapsed(tick) >= fade.duration.get() {
                self.transition = None;
            }
        } else {
            delta = target.displacement(self.tick, tick, self.rate);
        }
        self.tick = tick;
        Ok(Advance {
            motion: delta,
            event_count,
        })
    }

    pub fn evaluate_pose(&self, out: &mut PoseWorkspace) -> Result<(), AnimationError> {
        self.sample().evaluate(out)
    }
    pub fn sample(&self) -> PoseSample<'a> {
        let target = self.active.clip;
        let elapsed = self.active.elapsed(self.tick);
        if let Some(fade) = &self.transition {
            let source = fade.source.clip;
            let local = source.pose(fade.source.elapsed(self.tick), self.rate);
            if elapsed == 0 {
                return PoseSample {
                    skeleton: &source.skeleton,
                    local,
                    blend: None,
                };
            }
            return PoseSample {
                skeleton: &source.skeleton,
                local,
                blend: Some((
                    target.pose(elapsed, self.rate),
                    elapsed as f32 / fade.duration.get() as f32,
                )),
            };
        }
        target.sample_at(elapsed, self.rate)
    }
}
