//! Combine substeps only while the complete constraint graph is known.
//! This is speculative: workers write private results. A changed pair,
//! sleep transition or numerical error discards them all and reruns the
//! ordinary substeps, including capacity, event and failure handling.
use super::{
    Arc, Body, Hit, Mesh, SLEEP, SUBSTEPS, SharedJobs, State, Vec3, Workspace, advance_body,
    broad::BroadPhase, collide, dispatch, finite, rest, single,
};

#[derive(Clone, Copy)]
pub(super) enum Plan {
    Isolated,
    Connected,
}

pub(super) struct Tick<'a> {
    pub broad: &'a BroadPhase,
    pub gravity_step: Vec3,
}

impl Tick<'_> {
    pub fn accelerate(&self, b: &mut Body) -> bool {
        if b.quiet >= SLEEP {
            return false;
        }
        b.velocity += self.gravity_step;
        finite(b.velocity)
    }

    fn isolated(
        &self,
        state: &State,
        meshes: &[Option<Arc<Mesh>>],
        i: usize,
        dt: f32,
    ) -> Option<Hit> {
        let mut m = state.manifolds[i];
        let mut a = state.slots[m.pair[0].slot].unwrap();
        let b = state.slots[m.pair[1].slot].as_ref().unwrap();
        for _ in 0..SUBSTEPS {
            if !self.accelerate(&mut a) || !self.broad.retained(&a, b, dt) {
                return None;
            }
            if !single::solve_locked(&mut a, b, &mut m, dt) {
                m = collide(m.key(), &a, b, meshes, dt, Some(&m))?;
                single::solve(&mut a, b, &mut m);
            }
            let moving = advance_body(&mut a, dt).ok()?;
            let quiet = if moving { 0 } else { a.quiet };
            rest(&mut a, quiet);
            if a.quiet >= SLEEP {
                return None;
            }
        }
        Some(Hit {
            contact: m,
            body: Some(a),
            began: false,
        })
    }
}

impl Workspace {
    pub(super) fn plan_tick(&mut self, meshes: &[Option<Arc<Mesh>>]) -> Option<Plan> {
        let state = &self.next;
        if !state.joints.is_empty()
            || self.pairs.len() != state.manifolds.len()
            || !self.broad.plan(self.pairs.len(), meshes)
        {
            return None;
        }
        // Keep free bodies out of the constraint slices. Their own
        // conservative bounds must also hold at both substeps.
        self.drifting.clear();
        let bodies = state.slots.iter().flatten().filter(|b| b.dynamic());
        for body in bodies.clone() {
            if self.islands[body.key.slot].links == 0 {
                self.drifting.push(body.key.slot);
            }
        }
        let mut dynamics = bodies.filter(|b| self.islands[b.key.slot].links != 0);
        if self.reusable_groups {
            return dynamics
                .all(|b| self.islands[b.key.slot].local != usize::MAX)
                .then_some(Plan::Connected);
        }
        if dynamics.all(|b| self.islands[b.key.slot].links == 1)
            && state.manifolds.iter().all(|m| {
                let [i, j] = m.pair;
                !state.slots[j.slot].as_ref().unwrap().dynamic()
                    && (m.reusable || state.slots[i.slot].as_ref().unwrap().quiet < SLEEP)
            })
        {
            return Some(Plan::Isolated);
        }
        // If isolated and coupled contacts coexist, the ordinary solver
        // packed just the latter. Plan the entire graph once, provided
        // that all bodies participating in contacts are awake.
        if state.manifolds.iter().any(|m| {
            m.pair
                .iter()
                .any(|k| state.slots[k.slot].unwrap().quiet >= SLEEP)
        }) {
            return None;
        }
        for island in &mut self.islands {
            island.local = usize::MAX;
        }
        self.groups
            .pack(state, &mut self.islands, 0..state.manifolds.len());
        Some(Plan::Connected)
    }

    pub(super) fn try_tick(
        &mut self,
        state: &mut State,
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        gravity_step: Vec3,
        workers: Option<&SharedJobs>,
    ) -> bool {
        let Some(plan) = self.plan.take() else {
            return false;
        };
        let tick = Tick {
            broad: &self.broad,
            gravity_step,
        };
        // The ordinary substep leaves a complete second set of slots.
        // Structural edits discard the plan before those indices can change.
        for &i in &self.drifting {
            let mut b = state.slots[i].unwrap();
            if b.quiet >= SLEEP {
                if tick.broad.sweep(&b, dt).is_none() {
                    return false;
                }
            } else {
                for _ in 0..SUBSTEPS {
                    if !tick.accelerate(&mut b) || tick.broad.sweep(&b, dt).is_none() {
                        return false;
                    }
                    let Ok(moving) = advance_body(&mut b, dt) else {
                        return false;
                    };
                    let quiet = if moving { 0 } else { b.quiet };
                    rest(&mut b, quiet);
                    if b.quiet >= SLEEP {
                        return false;
                    }
                }
            }
            self.next.slots[i] = Some(b);
        }
        match plan {
            Plan::Isolated => {
                let pending = &mut self.pending;
                pending.clear();
                for (i, pair) in self.pairs.iter().enumerate() {
                    let b = state.slots[pair.ids[0].slot].as_ref().unwrap();
                    if b.quiet < SLEEP {
                        pending.push(i);
                    }
                }
                let hits = &mut self.hits;
                hits.resize(pending.len(), None);
                // Retry once if an isolated moving subset can keep the
                // same graph with fresh envelopes. Both attempts write
                // only to the temporary hit slots.
                let solve = |broad: &BroadPhase, hits: &mut [Option<Hit>]| {
                    let tick = Tick {
                        broad,
                        gravity_step,
                    };
                    dispatch(hits, workers, |k| {
                        let i = pending[k];
                        tick.isolated(state, meshes, i, dt)
                    });
                    hits.iter().all(Option::is_some)
                };
                if !solve(&self.broad, hits)
                    && (!self.broad.renew(&state.slots, &self.pairs, pending, dt)
                        || !solve(&self.broad, hits))
                {
                    return false;
                }
                for (&i, hit) in pending.iter().zip(hits.iter().flatten()) {
                    state.slots[hit.contact.pair[0].slot] = hit.body;
                    state.manifolds[i] = hit.contact;
                }
            }
            Plan::Connected => {
                if !self
                    .groups
                    .recompute(state, meshes, dt, workers, Some(&tick))
                {
                    return false;
                }
            }
        }
        for &i in &self.drifting {
            state.slots[i] = self.next.slots[i];
        }
        self.plan = Some(plan);
        true
    }
}
