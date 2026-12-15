use crate::Locomotion;
use sashiko_animation::{AnimationError, Clip, ClipTimeline, JointMask, LocalBuffer};
use std::{num::NonZeroU32, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Upper,
    Full,
}
/// A recording only needs timing. Display assets pair the same timeline with its masked pose.
pub enum ActionClip {
    Timeline(ClipTimeline),
    Posed {
        clip: Arc<Clip>,
        mask: JointMask,
    },
    /// Additive action, with frame zero as the neutral pose.
    Additive {
        clip: Arc<Clip>,
        mask: JointMask,
    },
}
impl ActionClip {
    fn timeline(&self) -> &ClipTimeline {
        match self {
            Self::Timeline(t) => t,
            Self::Posed { clip, .. } | Self::Additive { clip, .. } => clip.timeline(),
        }
    }
}
/// Higher-priority requests may take over within this range of elapsed fixed ticks.
pub struct Interrupt {
    pub window: std::ops::Range<u64>,
    /// Also accept a new instance of the same action, at most once per tick.
    pub restart: bool,
}
pub struct Action {
    pub id: u32,
    pub clip: ActionClip,
    pub slot: Slot,
    pub priority: u32,
    pub interrupt: Option<Interrupt>,
    /// Fixed ticks of visual fade in and out. Gameplay ownership changes immediately.
    pub fade_ticks: u32,
}
pub struct ActionSet(Vec<Action>);
impl ActionSet {
    pub fn new(mut actions: Vec<Action>) -> Result<Arc<Self>, AnimationError> {
        actions.sort_by_key(|a| a.id);
        if actions.windows(2).any(|w| w[0].id == w[1].id)
            || actions.iter().any(|a| a.clip.timeline().is_looping())
        {
            return Err(AnimationError::Invalid(
                "actions require unique IDs and one-shot clips",
            ));
        }
        if actions
            .iter()
            .any(|a| a.interrupt.as_ref().is_some_and(|r| r.window.is_empty()))
        {
            return Err(AnimationError::Invalid("empty interrupt window"));
        }
        let mut skeleton = None;
        for action in &actions {
            if let ActionClip::Posed { clip, mask } | ActionClip::Additive { clip, mask } =
                &action.clip
            {
                if !Arc::ptr_eq(clip.skeleton(), mask.skeleton())
                    || skeleton.is_some_and(|rig| !Arc::ptr_eq(rig, clip.skeleton()))
                {
                    return Err(AnimationError::Invalid("incompatible action skeleton"));
                }
                skeleton = Some(clip.skeleton());
            }
        }
        Ok(Arc::new(Self(actions)))
    }
}
/// Unique within a character's lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle(u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    UnknownAction,
    FullBodyActive,
    Protected,
    Priority,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notification {
    Started(u32, Handle),
    Rejected(u32, Rejection),
    Interrupted(Handle),
    Finished(Handle),
    MovementMarker(u32),
    ActionMarker(Handle, u32),
}
#[derive(Debug, PartialEq)]
pub struct TickResult {
    pub motion: sashiko_animation::RootMotion,
    pub notifications: usize,
}

#[derive(Clone, Copy)]
struct Playing {
    action: usize,
    handle: Handle,
    elapsed: u64,
}
impl Playing {
    fn weight(self, actions: &ActionSet) -> f32 {
        let duration = actions.0[self.action].fade_ticks;
        if duration == 0 {
            1.
        } else {
            (self.elapsed as f64 / f64::from(duration)).min(1.) as f32
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Layer {
    active: Option<Playing>,
    // Hold the last visible sample while its contribution decays.
    outgoing: Option<(Playing, u32)>,
}
impl Layer {
    fn retire(&mut self, actions: &ActionSet, finished: bool) {
        if let Some(play) = self.active.take() {
            let fade = actions.0[play.action].fade_ticks;
            // A completed one-tick action still has a final display sample.
            if finished || (fade > 0 && play.elapsed > 0) {
                self.outgoing = Some((play, fade));
            }
        }
    }
    fn update(
        &mut self,
        actions: &ActionSet,
        rate: NonZeroU32,
        emit: &mut impl FnMut(Notification),
    ) {
        if let Some((_, remaining)) = &mut self.outgoing {
            if *remaining <= 1 {
                self.outgoing = None;
            } else {
                *remaining -= 1;
            }
        }
        if let Some(play) = &mut self.active {
            play.elapsed += 1;
            let t = actions.0[play.action].clip.timeline();
            for id in t.events_at(play.elapsed, rate) {
                emit(Notification::ActionMarker(play.handle, id));
            }
            if t.finished_at(play.elapsed, rate) {
                emit(Notification::Finished(play.handle));
                self.retire(actions, true);
            }
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Slots {
    upper: Layer,
    full: Layer,
    serial: u64,
}
impl Slots {
    fn request(
        &mut self,
        id: u32,
        actions: &ActionSet,
        emit: &mut impl FnMut(Notification),
    ) -> Result<(), AnimationError> {
        let Ok(index) = actions.0.binary_search_by_key(&id, |a| a.id) else {
            emit(Notification::Rejected(id, Rejection::UnknownAction));
            return Ok(());
        };
        let incoming = &actions.0[index];
        if incoming.slot == Slot::Upper && self.full.active.is_some() {
            emit(Notification::Rejected(id, Rejection::FullBodyActive));
            return Ok(());
        }
        for play in [self.upper.active, self.full.active].into_iter().flatten() {
            let old = &actions.0[play.action];
            let reason = match &old.interrupt {
                Some(rule) if rule.window.contains(&play.elapsed) => {
                    let restart = rule.restart && play.action == index && play.elapsed > 0;
                    (!restart && incoming.priority <= old.priority).then_some(Rejection::Priority)
                }
                _ => Some(Rejection::Protected),
            };
            if let Some(reason) = reason {
                emit(Notification::Rejected(id, reason));
                return Ok(());
            }
        }
        self.serial = self
            .serial
            .checked_add(1)
            .ok_or(AnimationError::Invalid("action handle overflow"))?;
        for layer in [&mut self.upper, &mut self.full] {
            if let Some(play) = layer.active {
                emit(Notification::Interrupted(play.handle));
                layer.retire(actions, false);
            }
        }
        let target = match incoming.slot {
            Slot::Upper => &mut self.upper,
            Slot::Full => &mut self.full,
        };
        let handle = Handle(self.serial);
        target.active = Some(Playing {
            action: index,
            handle,
            elapsed: 0,
        });
        emit(Notification::Started(id, handle));
        Ok(())
    }
}

pub struct Character {
    locomotion: Locomotion,
    actions: Arc<ActionSet>,
    slots: Slots,
    tick: u64,
}
impl Character {
    pub fn new(locomotion: Locomotion, actions: Arc<ActionSet>) -> Self {
        Self {
            locomotion,
            actions,
            slots: Slots::default(),
            tick: 0,
        }
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn locomotion(&self) -> &Locomotion {
        &self.locomotion
    }
    /// Synchronize the gait with a footfall in another clip. Action clocks,
    /// the simulation tick and already delivered events are unchanged.
    pub fn align_stride(&mut self, phase: f64) -> Result<(), AnimationError> {
        self.locomotion.align_phase(phase)
    }

    /// Scale the distance per cycle of a distance-driven gait, e.g. for
    /// shorter sideways steps. This keeps actual speed, blend and action
    /// clocks intact. Reset restores unit scale.
    pub fn set_stride_scale(&mut self, scale: f32) -> Result<(), AnimationError> {
        if !scale.is_finite() || scale <= 0. {
            return Err(AnimationError::Invalid("invalid stride scale"));
        }
        self.locomotion.stride_scale = scale;
        Ok(())
    }

    /// Clear transient poses and stride after a teleport. Retain the handle generation.
    pub fn reset(&mut self) {
        self.locomotion = self.locomotion.restarted();
        self.slots = Slots {
            serial: self.slots.serial,
            ..Default::default()
        };
    }

    /// Commit one successive tick. Requests are arbitrated in input order before markers.
    /// On error, both the caller's output slice and the entire character remain unchanged.
    pub fn advance(
        &mut self,
        tick: u64,
        speed: f32,
        requests: &[u32],
        out: &mut [Notification],
    ) -> Result<TickResult, AnimationError> {
        if self.tick.checked_add(1) != Some(tick) {
            return Err(AnimationError::Invalid("expected next character tick"));
        }
        let rate = self.locomotion.tick_rate();
        let mut next = self.slots;
        let mut request_count = 0usize;
        for &id in requests {
            next.request(id, &self.actions, &mut |_| request_count += 1)?;
        }
        let full = next.full.active;
        let mut needed = request_count as u128;
        for play in [next.upper.active, full].into_iter().flatten() {
            let t = self.actions.0[play.action].clip.timeline();
            let elapsed = play.elapsed + 1;
            needed += t.event_count_at(elapsed, rate) + u128::from(t.finished_at(elapsed, rate));
        }
        let movement = self.locomotion.advance_if(speed, |events| {
            if full.is_none() {
                needed += events as u128;
            }
            if needed > out.len() as u128 {
                return Err(AnimationError::EventCapacity { required: needed });
            }
            Ok(())
        })?;
        let mut count = 0;
        let mut emit = |event| {
            out[count] = event;
            count += 1;
        };
        if !requests.is_empty() {
            let mut replay = self.slots;
            for &id in requests {
                replay
                    .request(id, &self.actions, &mut emit)
                    .expect("identical slots and requests passed preflight");
            }
        }
        let motion = if let Some(play) = full {
            self.actions.0[play.action]
                .clip
                .timeline()
                .motion_at_tick(play.elapsed + 1, rate)
        } else {
            for id in movement.events() {
                emit(Notification::MovementMarker(id));
            }
            movement.motion
        };
        next.upper.update(&self.actions, rate, &mut emit);
        next.full.update(&self.actions, rate, &mut emit);
        self.tick = tick;
        self.slots = next;
        Ok(TickResult {
            motion,
            notifications: count,
        })
    }

    /// Compose the settled tick into reusable storage. The sample can be submitted to
    /// a palette batch or evaluated into a full or partial pose workspace.
    pub fn compose(&self, out: &mut LocalBuffer) -> Result<(), AnimationError> {
        let (walk, jog) = self
            .locomotion
            .clips()
            .ok_or(AnimationError::Invalid("gaits have no display clips"))?;
        let (w, j, weight) = self.locomotion.sample();
        out.mix(&[
            (walk.sample_phase(w)?, 1. - weight),
            (jog.unwrap_or(walk).sample_phase(j)?, weight),
        ])?;
        self.apply_layers(out)
    }

    /// Apply the settled slots on a caller-composed base such as a blend space.
    /// Sampling does not advance the clock or emit notifications.
    pub fn apply_layers(&self, out: &mut LocalBuffer) -> Result<(), AnimationError> {
        let mut overlay = |play: Playing, strength: f32| {
            let rate = self.locomotion.tick_rate();
            match &self.actions.0[play.action].clip {
                ActionClip::Timeline(_) => {
                    Err(AnimationError::Invalid("action has no display clip"))
                }
                ActionClip::Posed { clip, mask } => {
                    out.overlay(clip.interpolated_at(play.elapsed, rate), mask, strength)
                }
                ActionClip::Additive { clip, mask } => out.additive(
                    clip.interpolated_at(play.elapsed, rate),
                    clip.sample_at(0, rate),
                    mask,
                    strength,
                ),
            }
        };
        for layer in [self.slots.upper, self.slots.full] {
            if let Some((play, remaining)) = layer.outgoing {
                let fade = self.actions.0[play.action].fade_ticks;
                overlay(
                    play,
                    if fade == 0 {
                        1.
                    } else {
                        play.weight(&self.actions) * (remaining as f32 / fade as f32)
                    },
                )?;
            }
            if let Some(play) = layer.active {
                overlay(play, play.weight(&self.actions))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gaits;
    use sashiko_animation::{LocalPose, PoseWorkspace, Skeleton};

    #[test]
    fn shorter_stride_advances_contacts_without_changing_speed_blend() {
        let rate = NonZeroU32::new(4).unwrap();
        let take = || {
            ClipTimeline::new(
                4,
                rate,
                true,
                vec![sashiko_animation::Marker { frame: 2, id: 7 }],
                vec![],
            )
            .unwrap()
        };
        let gaits = Gaits::from_timelines(take(), Some(take()), 1., 3., rate).unwrap();
        let gait = Locomotion::new(gaits).with_stride(&[(2., 2.)]).unwrap();
        let mut actor = Character::new(gait, ActionSet::new(vec![]).unwrap());
        let mut events = [Notification::MovementMarker(0); 2];
        actor.set_stride_scale(0.5).unwrap();
        let initial = actor.locomotion().sample();
        assert_eq!(
            actor.advance(1, 2., &[], &mut []),
            Err(AnimationError::EventCapacity { required: 1 })
        );
        assert_eq!(actor.locomotion().sample(), initial);
        assert_eq!(actor.tick(), 0);
        for bad in [0., -1., f32::NAN, f32::INFINITY] {
            assert!(actor.set_stride_scale(bad).is_err());
        }
        assert_eq!(
            actor
                .advance(1, 2., &[], &mut events)
                .unwrap()
                .notifications,
            1
        );
        assert!(matches!(events[0], Notification::MovementMarker(7)));
        assert_eq!(actor.locomotion().sample(), (0.5, 0.5, 0.5));
        actor.reset();
        assert_eq!(
            actor
                .advance(2, 2., &[], &mut events)
                .unwrap()
                .notifications,
            0
        );
        assert_eq!(actor.locomotion().sample(), (0.25, 0.25, 0.5));
    }

    #[test]
    fn interruption_uses_elapsed_ticks_and_is_atomic_on_notification_failure() {
        let rate = NonZeroU32::MIN;
        let gaits = Gaits::from_timelines(
            ClipTimeline::new(1, rate, true, vec![], vec![]).unwrap(),
            None,
            1.,
            2.,
            rate,
        )
        .unwrap();
        let action = |id, slot| Action {
            id,
            priority: id,
            slot,
            interrupt: Some(Interrupt {
                window: 2..4,
                restart: false,
            }),
            fade_ticks: 2,
            clip: ActionClip::Timeline(
                ClipTimeline::new(
                    5,
                    rate,
                    false,
                    vec![sashiko_animation::Marker { frame: 3, id: 9 }],
                    vec![],
                )
                .unwrap(),
            ),
        };
        let actions = ActionSet::new(vec![action(1, Slot::Upper), action(2, Slot::Full)]).unwrap();
        let mut actor = Character::new(Locomotion::new(gaits), actions);
        let mut out = [Notification::MovementMarker(0); 2];
        actor.advance(1, 0., &[1], &mut out).unwrap();
        let Notification::Started(_, first) = out[0] else {
            panic!()
        };
        actor.advance(2, 0., &[2], &mut out).unwrap();
        assert_eq!(out[0], Notification::Rejected(2, Rejection::Protected));
        let saved = out;
        assert_eq!(
            actor.advance(3, 0., &[2], &mut out[..1]),
            Err(AnimationError::EventCapacity { required: 2 })
        );
        assert_eq!(actor.tick(), 2);
        assert_eq!(out, saved);
        assert_eq!(
            actor.advance(3, 0., &[2], &mut out).unwrap().notifications,
            2
        );
        assert_eq!(out[0], Notification::Interrupted(first));
        let Notification::Started(2, second) = out[1] else {
            panic!()
        };
        let mut events = vec![];
        for tick in 4..=8 {
            let r = actor.advance(tick, 0., &[], &mut out).unwrap();
            events.extend_from_slice(&out[..r.notifications]);
        }
        assert_eq!(
            events,
            [
                Notification::ActionMarker(second, 9),
                Notification::Finished(second)
            ]
        );
    }
    #[test]
    fn additive_restart_preserves_base_and_cancels_old_events() {
        let rig = Skeleton::new(vec![None, Some(0)]).unwrap();
        let x = |dx| LocalPose::new([dx, 0., 0.], [0., 0., 0., 1.], [1.; 3]);
        let rate = NonZeroU32::MIN;
        let walk = Clip::new(rig.clone(), vec![x(5.), x(2.)], rate, true, vec![], vec![]).unwrap();
        let reach = Clip::new(
            rig.clone(),
            vec![x(0.), x(10.), x(3.), x(14.), x(6.), x(18.)],
            rate,
            false,
            vec![sashiko_animation::Marker { frame: 2, id: 9 }],
            vec![],
        )
        .unwrap();
        let action = Action {
            id: 1,
            slot: Slot::Upper,
            priority: 1,
            interrupt: Some(Interrupt {
                window: 0..3,
                restart: true,
            }),
            fade_ticks: 0,
            clip: ActionClip::Additive {
                clip: Arc::new(reach),
                mask: JointMask::new(&rig, vec![0., 0.5]).unwrap(),
            },
        };
        let gaits = Gaits::from_clips(Arc::new(walk), None, 1., 2., rate).unwrap();
        let mut actor = Character::new(
            Locomotion::new(gaits),
            ActionSet::new(vec![action]).unwrap(),
        );
        let mut out = [Notification::MovementMarker(0); 4];
        let mut local = LocalBuffer::new(&rig);
        let mut pose = PoseWorkspace::all(&rig);
        let mut events = vec![];
        for (tick, requests, expected) in [
            (1, &[1, 1][..], 9.),
            (2, &[1][..], 9.),
            (3, &[][..], 11.),
            (4, &[][..], 11.),
            (5, &[][..], 7.),
        ] {
            let result = actor.advance(tick, 0., requests, &mut out).unwrap();
            events.extend_from_slice(&out[..result.notifications]);
            for _ in 0..2 {
                actor.compose(&mut local).unwrap();
                local.sample().evaluate(&mut pose).unwrap();
                assert_eq!(pose.joint(0).unwrap()[3][0], 5.);
                assert_eq!(pose.joint(1).unwrap()[3][0], expected);
            }
        }
        assert!(matches!(events.as_slice(), [
            Notification::Started(1, a), Notification::Rejected(1, Rejection::Priority),
            Notification::Interrupted(b), Notification::Started(1, c),
            Notification::ActionMarker(d, 9), Notification::Finished(e),
        ] if a == b && a != c && c == d && c == e));
    }

    #[test]
    fn one_tick_action_without_a_fade_displays_its_terminal_sample_once() {
        let rig = Skeleton::new(vec![None]).unwrap();
        let clip = |x, looping| {
            Clip::new(
                rig.clone(),
                vec![LocalPose::new([x, 0., 0.], [0., 0., 0., 1.], [1.; 3])],
                NonZeroU32::MIN,
                looping,
                vec![],
                vec![],
            )
            .unwrap()
        };
        let walk = clip(0., true);
        let action = Action {
            id: 1,
            slot: Slot::Full,
            priority: 0,
            interrupt: None,
            fade_ticks: 0,
            clip: ActionClip::Posed {
                clip: Arc::new(clip(1., false)),
                mask: JointMask::new(&rig, vec![1.]).unwrap(),
            },
        };
        let gaits = Gaits::from_clips(Arc::new(walk), None, 1., 2., NonZeroU32::MIN).unwrap();
        let mut actor = Character::new(
            Locomotion::new(gaits),
            ActionSet::new(vec![action]).unwrap(),
        );
        let mut local = LocalBuffer::new(&rig);
        let mut pose = PoseWorkspace::all(&rig);
        let mut out = [Notification::MovementMarker(0); 2];
        for (tick, requests, expected) in [(1, &[1][..], 1.), (2, &[][..], 0.)] {
            let result = actor.advance(tick, 0., requests, &mut out).unwrap();
            if tick == 1 {
                assert!(
                    matches!(out,[Notification::Started(1,a),Notification::Finished(b)] if a==b)
                );
                assert_eq!(result.notifications, 2);
            }
            actor.compose(&mut local).unwrap();
            local.sample().evaluate(&mut pose).unwrap();
            assert_eq!(pose.joint(0).unwrap()[3][0], expected);
        }
    }
}
