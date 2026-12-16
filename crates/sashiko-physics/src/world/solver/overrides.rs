//! A velocity override leaves contact keys intact. Index the incident
//! constraints on the first edit between ticks so even one call per
//! body visits each constraint at most twice over the full batch.
use super::{BodyKey, PhysicsCapacity, PhysicsError, State, Vec3, reserved};

const END: usize = usize::MAX;

pub(super) struct Index {
    heads: Vec<usize>,
    // One next link for each end. Contacts precede joints.
    links: Vec<[usize; 2]>,
}

impl Index {
    pub(super) fn prepare(cap: PhysicsCapacity) -> Result<Self, PhysicsError> {
        Ok(Self {
            heads: reserved(cap.bodies)?,
            links: reserved(
                cap.contacts
                    .checked_add(cap.joints)
                    .ok_or(PhysicsError::Allocation)?,
            )?,
        })
    }

    pub(super) fn reset(&mut self) {
        self.heads.clear();
        self.links.clear();
    }

    // Only a step or structural edit can compute new impulses or change
    // the constraint list. Both reset the index before it can be used again.
    pub(super) fn clear_motion(&mut self, state: &mut State, key: BodyKey) {
        if state.manifolds.is_empty() && state.joints.is_empty() {
            return;
        }
        if self.heads.is_empty() {
            self.heads.resize(state.slots.len(), END);
            for pair in state
                .manifolds
                .iter()
                .map(|m| m.pair)
                .chain(state.joints.iter().map(|j| j.pair))
            {
                let index = self.links.len();
                self.links
                    .push(pair.map(|k| std::mem::replace(&mut self.heads[k.slot], index)));
            }
        }
        let mut index = std::mem::replace(&mut self.heads[key.slot], END);
        while index != END {
            let pair = if let Some(m) = state.manifolds.get_mut(index) {
                // Geometry may still support the persistent plan. It will
                // be tested again against the new motion before either solve.
                m.reusable = false;
                for p in &mut m.points[..m.len] {
                    p.normal_impulse = 0.;
                    p.rebound = 0.;
                    p.friction_impulse = Vec3::ZERO;
                }
                m.pair
            } else {
                let j = &mut state.joints[index - state.manifolds.len()];
                j.impulse = 0.;
                j.pair
            };
            let side = usize::from(pair[1] == key);
            state.slots[pair[1 - side].slot].as_mut().unwrap().awake();
            index = self.links[index][side];
        }
    }
}
