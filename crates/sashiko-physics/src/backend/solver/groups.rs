//! Pack disconnected constraint islands into disjoint slices. A fixed body
//! shared by two islands is read-only input and gets a local copy in each.
//! Sorting by source index preserves the original Gauss-Seidel order inside
//! each island, independent of how many islands one job visits.
use super::{
    Arc, Body, BodyKey, ITERATIONS, Island, Manifold, Mesh, Pair, PhysicsCapacity, PhysicsError,
    SLEEP, SharedJobs, State, Vec3, collide,
    impulse::{Mass, apply, iterate, masses, warm_start},
    length,
    persistent::Tick,
    planar, reserved, single, unit,
};
use crate::backend::Joint;
use std::sync::atomic::{AtomicBool, Ordering};

mod spatial;
mod support;

struct Refresh<'a> {
    state: &'a State,
    meshes: &'a [Option<Arc<Mesh>>],
    whole_tick: Option<&'a Tick<'a>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Contact(usize),
    Joint(usize),
}

// Only one solve runs at a time per island. All methods share this
// prepared storage and can abandon a trial before committing impulses.
#[derive(Clone, Copy)]
enum Prepared {
    Empty,
    Support(single::Translation),
    Weights([f32; 4]),
    Planar(planar::Projection),
    Spatial(Mass),
}

struct Row<T> {
    source: usize,
    local: [usize; 2],
    data: T,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Size {
    bodies: usize,
    contacts: usize,
    joints: usize,
}

pub(super) struct Groups {
    order: Vec<(usize, Source)>,
    sizes: Vec<Size>,
    bodies: Vec<Body>,
    prepared: Vec<Prepared>,
    contacts: Vec<Row<Manifold>>,
    joints: Vec<Row<Joint>>,
}

impl Groups {
    pub(super) fn prepare(cap: PhysicsCapacity) -> Result<Self, PhysicsError> {
        let count = cap
            .contacts
            .checked_add(cap.joints)
            .ok_or(PhysicsError::Allocation)?;
        Ok(Self {
            order: reserved(count)?,
            sizes: reserved(count.min(cap.bodies))?,
            // A dynamic body occurs once. A shared fixed endpoint may
            // require one copy per constraint. No row needs more than two.
            bodies: reserved(
                count
                    .checked_add(count.min(cap.bodies))
                    .ok_or(PhysicsError::Allocation)?,
            )?,
            prepared: reserved(cap.contacts)?,
            contacts: reserved(cap.contacts)?,
            joints: reserved(cap.joints)?,
        })
    }

    // The caller has checked the cached component layout. All mutable
    // state remains private to the work slices until the join succeeds.
    pub(super) fn recompute(
        &mut self,
        state: &mut State,
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        workers: Option<&SharedJobs>,
        whole_tick: Option<&Tick<'_>>,
    ) -> bool {
        let input = Refresh {
            state,
            meshes,
            whole_tick,
        };
        if !self.run(dt, workers, Some(&input)) {
            return false;
        }
        self.publish(state);
        true
    }

    // A complete previous island layout is reusable only while all of
    // its ordered candidate keys are still contacts, including the same
    // body incarnations. Recompute every contact, not just its impulse.
    // If a candidate misses, discard this speculative work before publishing.
    pub(super) fn refresh(
        &mut self,
        state: &mut State,
        pairs: &[Pair],
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        workers: Option<&SharedJobs>,
    ) -> bool {
        if !state.joints.is_empty()
            || self.contacts.len() != pairs.len()
            || state.manifolds.len() != pairs.len()
            || !self.contacts.iter().all(|row| {
                let key = pairs[row.source];
                key == row.data.key() && key == state.manifolds[row.source].key()
            })
            || self.bodies.iter().any(|b| {
                let current = state.slots[b.key.slot].as_ref().unwrap();
                current.dynamic() != b.dynamic() || (current.dynamic() && current.quiet >= SLEEP)
            })
        {
            return false;
        }
        self.recompute(state, meshes, dt, workers, None)
    }

    pub(super) fn solve(
        &mut self,
        state: &mut State,
        islands: &mut [Island],
        coupled: &[usize],
        dt: f32,
        workers: Option<&SharedJobs>,
    ) -> Result<(), PhysicsError> {
        if coupled.is_empty() && state.joints.is_empty() {
            return Ok(());
        }
        self.pack(state, islands, coupled.iter().copied());
        if self.order.is_empty() {
            return Ok(());
        }
        if !self.run(dt, workers, None) {
            return Err(PhysicsError::NumericalFailure);
        }
        self.publish(state);
        Ok(())
    }

    pub(super) fn pack(
        &mut self,
        state: &State,
        islands: &mut [Island],
        contacts: impl Iterator<Item = usize>,
    ) {
        self.order.clear();
        for i in contacts {
            let k = state.manifolds[i].pair[0].slot;
            self.order.push((islands[k].parent, Source::Contact(i)));
        }
        for (i, j) in state.joints.iter().enumerate() {
            let [a, b] = j.pair;
            let k = if state.slots[a.slot].unwrap().dynamic() {
                a.slot
            } else {
                b.slot
            };
            if islands[islands[k].parent].quiet < SLEEP {
                self.order.push((islands[k].parent, Source::Joint(i)));
            }
        }
        self.order.sort_unstable();
        self.bodies.clear();
        self.contacts.clear();
        self.joints.clear();
        self.sizes.clear();
        for group in self.order.chunk_by(|a, b| a.0 == b.0) {
            let base = self.bodies.len();
            let mut size = Size::default();
            // A slot below base belongs to an earlier island. Only
            // infinite-mass endpoints can appear in multiple slices.
            let mut endpoints = |pair: [BodyKey; 2]| {
                pair.map(|k| {
                    let local = &mut islands[k.slot].local;
                    if *local == usize::MAX || *local < base {
                        *local = self.bodies.len();
                        self.bodies.push(state.slots[k.slot].unwrap());
                    }
                    *local - base
                })
            };
            for &(_, src) in group {
                match src {
                    Source::Contact(i) => {
                        let data = state.manifolds[i];
                        self.contacts.push(Row {
                            source: i,
                            local: endpoints(data.pair),
                            data,
                        });
                        size.contacts += 1;
                    }
                    Source::Joint(i) => {
                        let data = state.joints[i];
                        self.joints.push(Row {
                            source: i,
                            local: endpoints(data.pair),
                            data,
                        });
                        size.joints += 1;
                    }
                }
            }
            size.bodies = self.bodies.len() - base;
            self.sizes.push(size);
        }
        self.prepared.resize(self.contacts.len(), Prepared::Empty);
    }

    fn run(
        &mut self,
        dt: f32,
        workers: Option<&SharedJobs>,
        refresh: Option<&Refresh<'_>>,
    ) -> bool {
        let failed = AtomicBool::new(false);
        let work = Work {
            failed: &failed,
            bodies: &mut self.bodies,
            prepared: &mut self.prepared,
            contacts: &mut self.contacts,
            joints: &mut self.joints,
        };
        if let Some(team) = workers
            .filter(|w| w.parallelism().get() > 1 && self.order.len() >= 32 && self.sizes.len() > 1)
        {
            team.with(|jobs| {
                jobs.scope(|s| {
                    let rows = self.order.len();
                    let participants = s.parallelism().get();
                    // Leave room to steal work from the expensive islands
                    // as the range of iteration counts widens in a pile.
                    let chunks = if rows / participants >= 256 { 8 } else { 3 };
                    let grain = rows.div_ceil(participants * chunks).max(8);
                    let mut rest = work;
                    let mut sizes = &self.sizes[..];
                    while !sizes.is_empty() {
                        let mut n = 0;
                        let mut rows = 0;
                        while n < sizes.len() && rows < grain {
                            rows += sizes[n].contacts + sizes[n].joints;
                            n += 1;
                        }
                        if n == sizes.len() {
                            break;
                        }
                        let (part, tail) = sizes.split_at(n);
                        let (chunk, remainder) = rest.split(part);
                        s.spawn(move || chunk.run(part, dt, refresh, None));
                        sizes = tail;
                        rest = remainder;
                    }
                    rest.run(sizes, dt, refresh, None);
                })
            });
        } else {
            work.run(&self.sizes, dt, refresh, workers);
        }
        !failed.into_inner()
    }

    fn publish(&self, state: &mut State) {
        for b in self.bodies.iter().filter(|b| b.dynamic()) {
            let to = state.slots[b.key.slot].as_mut().unwrap();
            *to = *b;
        }
        for row in &self.contacts {
            state.manifolds[row.source] = row.data;
        }
        for row in &self.joints {
            state.joints[row.source].impulse = row.data.impulse;
        }
    }
}

struct Work<'a> {
    failed: &'a AtomicBool,
    bodies: &'a mut [Body],
    prepared: &'a mut [Prepared],
    contacts: &'a mut [Row<Manifold>],
    joints: &'a mut [Row<Joint>],
}

impl Work<'_> {
    fn split(self, sizes: &[Size]) -> (Self, Self) {
        let (a, x) = self
            .bodies
            .split_at_mut(sizes.iter().map(|s| s.bodies).sum());
        let (b, y) = self
            .contacts
            .split_at_mut(sizes.iter().map(|s| s.contacts).sum());
        let (e, f) = self.prepared.split_at_mut(b.len());
        let (c, z) = self
            .joints
            .split_at_mut(sizes.iter().map(|s| s.joints).sum());
        (
            Self {
                failed: self.failed,
                bodies: a,
                prepared: e,
                contacts: b,
                joints: c,
            },
            Self {
                failed: self.failed,
                bodies: x,
                prepared: f,
                contacts: y,
                joints: z,
            },
        )
    }

    fn run(
        mut self,
        mut sizes: &[Size],
        dt: f32,
        refresh: Option<&Refresh<'_>>,
        workers: Option<&SharedJobs>,
    ) {
        let whole_tick = refresh.is_some_and(|input| input.whole_tick.is_some());
        let steps = if whole_tick { super::SUBSTEPS } else { 1 };
        while let Some(size) = sizes.first() {
            // Every slice is speculative until the join. Once one island
            // has failed, further private work will also be discarded.
            if self.failed.load(Ordering::Relaxed) {
                return;
            }

            let batched = (2..=planar::LIMIT).contains(&size.contacts)
                && size.bodies <= planar::LIMIT
                && size.joints == 0
                && sizes
                    .get(..4)
                    .is_some_and(|four| four.iter().all(|s| s == size));
            let count = if batched { 4 } else { 1 };
            let (mut group, tail) = self.split(&sizes[..count]);
            sizes = &sizes[count..];
            if let Some(input) = refresh {
                for b in &mut *group.bodies {
                    *b = input.state.slots[b.key.slot].unwrap();
                }
            }
            for substep in 0..steps {
                if let Some(input) = refresh {
                    for k in 0..count {
                        if !group.one(k, size).update(input, dt, substep, workers) {
                            group.failed.store(true, Ordering::Relaxed);
                            return;
                        }
                    }
                }
                let done = batched && group.batch(size);
                for k in 0..count {
                    let mut unit = group.one(k, size);
                    if !done {
                        unit.constrain(dt, whole_tick);
                    }
                    if !unit.integrate(dt, whole_tick) {
                        group.failed.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
            self = tail;
        }
    }

    // A single large island still has independent narrow-phase rows.
    // Use the shared team here only if the caller did not split islands.
    fn update(
        &mut self,
        input: &Refresh<'_>,
        dt: f32,
        substep: u16,
        workers: Option<&SharedJobs>,
    ) -> bool {
        if let Some(tick) = input.whole_tick {
            for b in self.bodies.iter_mut().filter(|b| b.dynamic()) {
                if !tick.accelerate(b) {
                    return false;
                }
            }
        }
        let bodies = &*self.bodies;
        let update = |row: &mut Row<Manifold>| {
            let old = if substep == 0 {
                &input.state.manifolds[row.source]
            } else {
                &row.data
            };
            let [i, j] = row.local;
            let (a, b) = (&bodies[i], &bodies[j]);
            if let Some(tick) = input.whole_tick
                && !tick.broad.retained(a, b, dt)
            {
                return false;
            }
            let Some(contact) = collide(old.key(), a, b, input.meshes, dt, Some(old)) else {
                return false;
            };

            row.data = contact;
            true
        };
        if let Some(team) =
            workers.filter(|t| t.parallelism().get() > 1 && self.contacts.len() >= 128)
        {
            let failed = self.failed;
            team.with(|jobs| {
                jobs.scope(|s| {
                    s.for_each_chunk_mut(self.contacts, 16.try_into().unwrap(), |_, chunk| {
                        if !failed.load(Ordering::Relaxed) && !chunk.iter_mut().all(update) {
                            failed.store(true, Ordering::Relaxed);
                        }
                    })
                })
            });
            !failed.load(Ordering::Relaxed)
        } else {
            self.contacts.iter_mut().all(update)
        }
    }

    fn constrain(&mut self, dt: f32, whole_tick: bool) {
        // A persistent layout may contain both stacks and isolated
        // contacts. Use exactly the same kernel as a fresh narrow phase.
        if whole_tick
            && let [row] = &mut *self.contacts
            && !self.bodies[row.local[1]].dynamic()
        {
            let [a, b] = self.bodies.get_disjoint_mut(row.local).unwrap();
            super::single::solve(a, b, &mut row.data);
            return;
        }
        if self.joints.is_empty()
            && !self.contacts.is_empty()
            && ((self.contacts.len() > 1 && (self.balanced() || self.centered())) || self.planar())
        {
            return;
        }
        for (m, slot) in self.contacts.iter().zip(&mut *self.prepared) {
            let [a, b] = self.bodies.get_disjoint_mut(m.local).unwrap();
            *slot = Prepared::Spatial(masses(a, b, &m.data));
            warm_start(a, b, &m.data);
        }
        for j in &*self.joints {
            let [a, b] = self.bodies.get_disjoint_mut(j.local).unwrap();
            let n = unit(a.pose.translation - b.pose.translation).unwrap_or(Vec3::Y);
            apply(a, b, [Vec3::ZERO; 2], n * j.data.impulse);
        }
        for _ in 0..ITERATIONS {
            let mut changed = false;
            for j in &mut *self.joints {
                let [a, b] = self.bodies.get_disjoint_mut(j.local).unwrap();
                let v = a.pose.translation - b.pose.translation;
                let n = unit(v).unwrap_or(Vec3::Y);
                let approach = (a.velocity - b.velocity).dot(n);
                let lambda = (0.2 * (j.data.distance - length(v)) / dt - approach)
                    / (a.inv_mass + b.inv_mass);
                j.data.impulse += lambda;
                apply(a, b, [Vec3::ZERO; 2], n * lambda);
                changed |= lambda != 0.;
            }
            for (m, slot) in self.contacts.iter_mut().zip(&*self.prepared) {
                let [a, b] = self.bodies.get_disjoint_mut(m.local).unwrap();
                let Prepared::Spatial(mass) = slot else {
                    unreachable!()
                };
                changed |= iterate(a, b, &mut m.data, mass);
            }
            if !changed {
                break;
            }
        }
    }

    // The slices passed here contain identical counts for every lane.
    fn one(&mut self, k: usize, s: &Size) -> Work<'_> {
        Work {
            failed: self.failed,
            bodies: &mut self.bodies[k * s.bodies..(k + 1) * s.bodies],
            contacts: &mut self.contacts[k * s.contacts..(k + 1) * s.contacts],
            prepared: &mut self.prepared[k * s.contacts..(k + 1) * s.contacts],
            joints: &mut self.joints[k * s.joints..(k + 1) * s.joints],
        }
    }

    fn integrate(&mut self, dt: f32, whole_tick: bool) -> bool {
        // A connected set sleeps and wakes together. An active island
        // owns all its dynamic bodies, including integration and rest.
        let mut quiet = SLEEP;
        for body in self.bodies.iter_mut().filter(|b| b.dynamic()) {
            match super::advance_body(body, dt) {
                Ok(true) => quiet = 0,
                Ok(false) => quiet = quiet.min(body.quiet),
                Err(_) => return false,
            }
        }
        for body in self.bodies.iter_mut().filter(|b| b.dynamic()) {
            super::rest(body, quiet);
        }
        !whole_tick || quiet + 1 < SLEEP
    }
}
