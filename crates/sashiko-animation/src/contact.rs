//! Sustained contacts are queried at a phase. Unlike point events they can
//! span a loop boundary and can be sampled repeatedly without a cursor.
use super::{AnimationError, ClipTimeline, Invalid};

/// A half-open interval in normalized clip time. Each take describes one
/// stride. A duration of 1 holds the contact for the entire cycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactWindow {
    pub start: f64,
    pub duration: f64,
}

impl ContactWindow {
    /// Accepts an unwrapped phase, including negative synchronization offsets.
    pub fn contains(self, phase: f64) -> bool {
        (phase - self.start).rem_euclid(1.) < self.duration
    }

    /// Interpolate starts along the shorter arc of the cycle. Use synchronized
    /// contacts and a weight in [0, 1].
    pub fn lerp(self, other: Self, weight: f32) -> Self {
        let t = f64::from(weight);
        let delta = other.start - self.start;
        Self {
            start: if delta == 0. {
                self.start
            } else {
                (self.start + (delta - delta.round()) * t).rem_euclid(1.)
            },
            duration: self.duration + (other.duration - self.duration) * t,
        }
    }
}

impl ClipTimeline {
    /// The endpoint is in the destination rig's joint order. Only looping
    /// timelines may have contact continuing into the next cycle.
    pub fn with_contacts(
        mut self,
        mut contacts: Vec<(usize, ContactWindow)>,
    ) -> Result<Self, AnimationError> {
        contacts.sort_unstable_by_key(|(joint, _)| *joint);
        if contacts.windows(2).any(|w| w[0].0 == w[1].0)
            || contacts.iter().any(|(_, c)| {
                !(0.0..1.0).contains(&c.start)
                    || !(c.duration > 0. && c.duration <= 1.)
                    || (!self.looping && c.start + c.duration > 1.)
            })
        {
            return Err(Invalid("invalid or duplicate contact window"));
        }
        self.contacts = contacts.into_boxed_slice();
        Ok(self)
    }

    pub fn contact(&self, joint: usize) -> Option<ContactWindow> {
        self.contacts
            .binary_search_by_key(&joint, |c| c.0)
            .ok()
            .map(|i| self.contacts[i].1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clip, LocalPose, Skeleton};
    use std::num::NonZeroU32;

    #[test]
    fn a_hold_crosses_the_seam_only_for_a_loop() {
        let clip =
            |looping| ClipTimeline::new(2, NonZeroU32::MIN, looping, vec![], vec![]).unwrap();
        let hold = ContactWindow {
            start: 0.875,
            duration: 0.25,
        };
        let other = ContactWindow {
            start: 0.125,
            duration: 0.5,
        };
        assert!(clip(false).with_contacts(vec![(0, hold)]).is_err());
        assert!(
            clip(true)
                .with_contacts(vec![(0, hold), (0, other)])
                .is_err()
        );
        let timeline = clip(true)
            .with_contacts(vec![(2, other), (0, hold)])
            .unwrap();
        let a = timeline.contact(0).unwrap();
        assert!(a.contains(-0.125) && a.contains(1.) && !a.contains(0.125));
        assert_eq!(
            a.lerp(timeline.contact(2).unwrap(), 0.5),
            ContactWindow {
                start: 0.,
                duration: 0.375
            }
        );
        assert!(timeline.contact(1).is_none());
        let rig = Skeleton::new(vec![None]).unwrap();
        assert!(Clip::from_timeline(rig, vec![LocalPose::IDENTITY; 2], timeline).is_err());
    }
}
