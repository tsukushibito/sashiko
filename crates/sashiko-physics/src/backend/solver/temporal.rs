//! Temporal contact solve for many bodies rotating about several axes.
//! Build the swept graph once per tick, keep both integration steps,
//! update point separation between them, and solve disjoint contacts in
//! parallel even when the dynamic bodies form one large connected island.
use super::{
    Arc, Body, Manifold, Mesh, PhysicsCapacity, PhysicsError, SLEEP, SUBSTEPS, SharedJobs, State,
    Vec3, Workspace, advance_body, reserved, rest,
};
use crate::backend::{PhysicsConfig, Shape};
use sashiko_jobs::JobScope;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

mod packet;
mod stabilize;
use packet::Packet;
use stabilize::Supports;

const MIN_SPINNING: usize = 32;
const COLORS: usize = 16;
const BINS: usize = COLORS * 8;
const PASSES: usize = 4;

// Select from physical input alone, never from a prior plan, available
// scratch, or the worker count. Fast translation and large angular sweeps
// require new geometry in each half step. Prescribed motion, bounce and
// joints retain the ordinary solver's event and impact handling.
pub(super) fn eligible(state: &State, config: &PhysicsConfig) -> bool {
    if state.slots.len() < MIN_SPINNING || !state.joints.is_empty() {
        return false;
    }
    let dt = config.timestep;
    let mut spinning = 0;
    for b in state.slots.iter().flatten() {
        if b.target.is_some() || b.material.restitution != 0. {
            return false;
        }
        if !b.dynamic() {
            continue;
        }
        let Shape::Box(half) = b.shape else {
            return false;
        };
        let h = half.x().min(half.y()).min(half.z());
        let end = b.velocity + config.gravity * dt;
        if b.velocity.dot(b.velocity).max(end.dot(end)) * dt * dt > h * h
            || b.spin.dot(b.spin) * dt * dt > 0.16
        {
            return false;
        }
        if b.spin != Vec3::ZERO && b.spin.to_array().into_iter().filter(|&s| s != 0.).count() > 1 {
            spinning += 1;
        }
    }
    spinning >= MIN_SPINNING
}

// Each dynamic endpoint has one writer per color. The join orders
// successive colors. Relaxed atomics allow safe scatter through a shared
// slice. Store two f32 bit patterns per word to halve the accesses
// for the six components of linear and angular velocity.
#[repr(align(32))]
#[derive(Default)]
struct Slot {
    motion: [AtomicU64; 3],
    used: u32,
    dynamic: bool,
}

impl Slot {
    #[inline(always)]
    fn get(&self) -> [Vec3; 2] {
        let [[x, y], [z, rx], [ry, rz]] = self.motion.each_ref().map(|word| {
            let bits = word.load(Relaxed);
            [
                f32::from_bits(bits as u32),
                f32::from_bits((bits >> 32) as u32),
            ]
        });
        [Vec3::new(x, y, z), Vec3::new(rx, ry, rz)]
    }

    #[inline(always)]
    fn set(&self, v: Vec3, w: Vec3) {
        let [x, y, z] = v.to_array();
        let [rx, ry, rz] = w.to_array();
        for (word, [a, b]) in self.motion.iter().zip([[x, y], [z, rx], [ry, rz]]) {
            word.store(
                u64::from(a.to_bits()) | (u64::from(b.to_bits()) << 32),
                Relaxed,
            );
        }
    }
}

pub(super) struct Graph {
    state: Vec<Slot>,
    // Indexed by manifold. First the bin number, then the packet lane
    // for parallel publication. Sleeping contacts have no lane.
    lanes: Vec<usize>,
    packets: Vec<Packet>,
}

impl Graph {
    pub(super) fn prepare(cap: PhysicsCapacity) -> Result<Self, PhysicsError> {
        // Each nonempty bin may need one final partial packet.
        Ok(Self {
            state: reserved(cap.bodies)?,
            lanes: reserved(cap.contacts)?,
            packets: reserved(cap.contacts.min(cap.contacts.div_ceil(4) + BINS))?,
        })
    }

    // First available color in stable manifold order. Each color has
    // eight bins (1..4 anchors, fixed or dynamic second endpoint). Fixed
    // supports have no writable state and can be shared by all colors.
    fn schedule(
        &mut self,
        slots: &[Option<Body>],
        contacts: &[Manifold],
        active: &[usize],
    ) -> Option<[usize; COLORS]> {
        self.state.resize_with(slots.len(), Slot::default);
        for b in slots.iter().flatten() {
            let lane = &mut self.state[b.key.slot];
            lane.used = 0;
            lane.dynamic = b.dynamic();
            lane.set(b.velocity, b.spin);
        }
        self.lanes.resize(contacts.len(), usize::MAX);
        if active.len() != contacts.len() {
            self.lanes.fill(usize::MAX);
        }
        let mut counts = [0usize; BINS];
        for &index in active {
            let m = &contacts[index];
            let [a, b] = m.pair.map(|k| k.slot);
            let moving = self.state[b].dynamic;
            let color = (self.state[a].used | self.state[b].used).trailing_ones() as usize;
            if color >= COLORS {
                return None;
            }
            self.state[a].used |= 1 << color;
            if moving {
                self.state[b].used |= 1 << color;
            }
            let bin = color * 8 + usize::from(moving) * 4 + m.len - 1;
            self.lanes[index] = bin;
            counts[bin] += 1;
        }
        let mut end = [0; COLORS];
        let mut total = 0;
        for (i, bin) in counts.iter_mut().enumerate() {
            let size = bin.div_ceil(4);
            *bin = total * 4;
            total += size;
            end[i / 8] = total;
        }
        self.packets.resize_with(total, Packet::default);
        for &index in active {
            let cursor = &mut counts[self.lanes[index]];
            self.lanes[index] = *cursor;
            let group = &mut self.packets[*cursor / 4].source;
            if (*cursor).is_multiple_of(4) {
                group.fill(index);
            } else {
                group[*cursor % 4] = index;
            }
            *cursor += 1;
        }
        Some(end)
    }
}

fn sweep(
    rows: &mut [Packet],
    end: &[usize],
    workers: Option<&JobScope<'_, '_>>,
    solve: impl Fn(&mut Packet) + Send + Sync,
) {
    let mut start = 0;
    for &i in end {
        let chunk = &mut rows[start..i];
        start = i;
        if let Some(team) = workers.filter(|t| chunk.len() >= 24 && t.parallelism().get() > 1) {
            team.scope(|s| {
                // Amortize each color's join and leave room for stealing.
                // On large teams cap short waves to limit contention on the
                // submitting queue. Allow more splits as the wave grows.
                let n = s.parallelism().get();
                let ranges = if n <= 8 {
                    n * 2
                } else {
                    (n * 2).min(8.max(chunk.len().div_ceil(128)))
                };
                let grain = chunk.len().div_ceil(ranges).max(12);
                let (host, workers) = chunk.split_at_mut(grain);
                for batch in workers.chunks_mut(grain) {
                    let solve = &solve;
                    s.spawn(move || batch.iter_mut().for_each(solve));
                }
                host.iter_mut().for_each(&solve);
            });
        } else {
            chunk.iter_mut().for_each(&solve);
        }
    }
}

// Body slots are private to each range. Defer the island-wide wake
// decision until both integrations are complete.
fn integrate(
    slots: &mut [Option<Body>],
    state: &[Slot],
    dt: f32,
    next_gravity: Option<Vec3>,
    supports: &Supports,
    scope: Option<&JobScope<'_, '_>>,
) -> Result<(), PhysicsError> {
    use std::sync::atomic::AtomicBool;
    let error = AtomicBool::new(false);
    let run = |_: usize, chunk: &mut [Option<Body>]| {
        for b in chunk
            .iter_mut()
            .flatten()
            .filter(|b| b.dynamic() && b.quiet < SLEEP)
        {
            let lane = &state[b.key.slot];
            [b.velocity, b.spin] = lane.get();
            match advance_body(b, dt) {
                Ok(true) => b.quiet = 0,
                Ok(false) => (),
                Err(_) => {
                    error.store(true, Relaxed);
                    return;
                }
            }
            if let Some(g) = next_gravity {
                let next = b.velocity + g;
                if !super::finite(next) {
                    error.store(true, Relaxed);
                    return;
                }
                lane.set(next, b.spin);
            } else if !supports.correct(b) {
                error.store(true, Relaxed);
                return;
            }
        }
    };
    if let Some(j) = scope.filter(|_| slots.len() >= 256) {
        j.scope(|s| s.for_each_chunk_mut(slots, 64.try_into().unwrap(), run));
    } else {
        run(0, slots);
    }
    if error.into_inner() {
        Err(PhysicsError::NumericalFailure)
    } else {
        Ok(())
    }
}

impl Workspace {
    // Work stays private until every color has finished. If a body has
    // too many neighbours to color, abandon the plan without dropping
    // a constraint and start again from the unmodified input.
    pub(super) fn temporal_tick(
        &mut self,
        initial: &State,
        meshes: &[Option<Arc<Mesh>>],
        config: &PhysicsConfig,
        workers: Option<&SharedJobs>,
    ) -> Result<bool, PhysicsError> {
        self.invalidate();
        self.next.copy_structure(initial);
        self.next.events.clear();
        let dt = config.timestep / f32::from(SUBSTEPS);
        let gravity = config.gravity * dt;
        self.gravity(gravity)?;
        self.broad.collect(
            &self.next.slots,
            meshes,
            config.timestep,
            (&mut self.pairs, &mut self.pending),
            config.capacity.pairs,
            workers,
        )?;
        // A nonzero counter can already be accumulating quiet time
        // before a body sleeps. Only a counter of zero is safe to ignore.
        let all_reset = self
            .next
            .slots
            .iter()
            .flatten()
            .all(|b| !b.dynamic() || b.quiet == 0);
        self.temporal_contacts(
            all_reset,
            &initial.manifolds,
            meshes,
            config.timestep,
            config.capacity.contacts,
            workers,
        )?;
        // With all counters reset every constraint participates. The
        // final rest update will start at zero for every island, so no
        // union or propagation of the minimum counter is necessary.
        if all_reset {
            self.coupled.clear();
            self.coupled.extend(0..self.next.manifolds.len());
        } else {
            self.index_links::<true>();
            self.connect::<true>();
        }
        let Some(end) = self
            .graph
            .schedule(&self.next.slots, &self.next.manifolds, &self.coupled)
        else {
            return Ok(false);
        };
        let Graph {
            state,
            packets,
            lanes,
        } = &mut self.graph;
        let slots = &mut self.next.slots;
        let contacts = &mut self.next.manifolds;
        let team = workers.filter(|w| w.parallelism().get() > 1 && packets.len() >= 24);
        let supports = Supports::new(&initial.slots, meshes, self.broad.tree());
        // The contact keys stay immutable across both solves. Compute
        // transitions alongside the first solve, before publishing the
        // new impulses into these same manifolds.
        for phase in 0..SUBSTEPS {
            let contacts = &*contacts;
            let events = &mut self.next.events;
            let new = &mut self.touching;
            let old = &mut self.next.touching;
            let mut solve = |scope: Option<&JobScope<'_, '_>>| {
                if phase == 0 {
                    sweep(packets, &end, scope, |block| {
                        block.prepare(contacts, slots, state, dt)
                    });
                } else {
                    sweep(packets, &end, scope, |block| {
                        block.refresh(slots, state, dt)
                    });
                }
                for _ in 0..PASSES {
                    sweep(packets, &end, scope, |block| block.solve(state));
                }
                integrate(
                    slots,
                    state,
                    dt,
                    (phase + 1 < SUBSTEPS).then_some(gravity),
                    &supports,
                    scope,
                )
            };
            if let Some(team) = team {
                team.with(|j| {
                    j.batch(|scope| {
                        if phase == 0 {
                            scope.spawn(move || super::transitions(contacts, old, new, events));
                        }
                        solve(Some(scope))
                    })
                })?;
            } else {
                if phase == 0 {
                    super::transitions(contacts, old, new, events);
                }
                solve(None)?;
            }
        }
        if !all_reset {
            // Reset each moving island once both substeps have finished.
            for b in slots
                .iter()
                .flatten()
                .filter(|b| b.dynamic() && b.quiet == 0)
            {
                let parent = self.islands[b.key.slot].parent;
                self.islands[parent].quiet = 0;
            }
        }
        let publish = |start: usize, chunk: &mut [Manifold]| {
            for (m, &lane) in chunk.iter_mut().zip(&lanes[start..]) {
                if lane != usize::MAX {
                    packets[lane / 4].publish_lane(m, lane % 4);
                }
            }
        };
        if let Some(team) = team.filter(|_| contacts.len() >= 384) {
            team.with(|j| {
                j.scope(|s| s.for_each_chunk_mut(contacts, 64.try_into().unwrap(), publish))
            });
        } else {
            publish(0, contacts);
        }
        for b in slots
            .iter_mut()
            .flatten()
            .filter(|b| b.dynamic() && b.quiet < SLEEP)
        {
            // Any motion in this tick starts a new quiet interval.
            let quiet = if all_reset {
                0
            } else {
                let parent = self.islands[b.key.slot].parent;
                self.islands[parent].quiet
            };
            rest(b, if quiet == 0 { 0 } else { quiet + SUBSTEPS - 1 });
        }
        Ok(true)
    }

    // With all sleep counters reset there is no wake propagation or
    // sleeping contact to preserve. For large sweeps, avoid a serial
    // compaction pass over several MB of manifolds. Each job compacts
    // its own run in the ordinary solver's prepared hit buffer. A second
    // wave copies these runs in input order after checking the total.
    fn collect_active(
        &mut self,
        previous: &[Manifold],
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        limit: usize,
        team: &SharedJobs,
        empty: Manifold,
    ) -> Result<(), PhysicsError> {
        let slots = &self.next.slots;
        let pairs = &self.pairs;
        let contacts = &mut self.next.manifolds;
        self.hits.resize(pairs.len(), None);
        let hits = &mut self.hits;
        let mut counts = [0usize; 64];
        let ranges = (team.parallelism().get() * 2).min(counts.len());
        let width = pairs.len().div_ceil(ranges);
        let fill = |start: usize, out: &mut [Option<super::Hit>], count: &mut usize| {
            let batch = &pairs[start..start + out.len()];
            let mut used = 0;
            for (pair, source) in super::match_history(batch, previous) {
                let [a, b] = pair.ids.map(|k| slots[k.slot].as_ref().unwrap());
                let old = previous.get(source);
                if let Some(contact) = super::create::<true>(pair, a, b, meshes, dt, old) {
                    out[used] = Some(super::Hit {
                        contact,
                        body: None,
                        began: old.is_none(),
                    });
                    used += 1;
                }
            }
            *count = used;
        };
        team.with(|jobs| {
            jobs.batch(|batch| {
                batch.scope(|s| {
                    let mut runs = hits.chunks_mut(width).zip(&mut counts);
                    let (first, n) = runs.next().unwrap();
                    for (i, (out, count)) in runs.enumerate() {
                        let fill = &fill;
                        s.spawn(move || fill((i + 1) * width, out, count));
                    }
                    fill(0, first, n);
                });
                let total = counts.iter().sum();
                if total > limit {
                    return Err(PhysicsError::Capacity(super::Limit::Contacts));
                }
                contacts.resize(total, empty);
                batch.scope(|s| {
                    let mut rest = contacts.as_mut_slice();
                    for (run, count) in hits.chunks(width).zip(counts) {
                        if count == 0 {
                            continue;
                        }
                        let (out, tail) = rest.split_at_mut(count);
                        rest = tail;
                        s.spawn(move || {
                            for (m, hit) in out.iter_mut().zip(run) {
                                *m = hit.as_ref().unwrap().contact;
                            }
                        });
                    }
                });
                Ok(())
            })
        })
    }

    // Each pair can write directly into the next frame's contact array
    // when it fits. Otherwise use the general hit buffer: misses cannot
    // count against the actual contact limit.
    fn temporal_contacts(
        &mut self,
        all_reset: bool,
        previous: &[Manifold],
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        limit: usize,
        workers: Option<&SharedJobs>,
    ) -> Result<(), PhysicsError> {
        let slots = &self.next.slots;
        let pairs = &self.pairs;
        if pairs.is_empty() {
            self.next.manifolds.clear();
            return Ok(());
        }
        // A zero-length manifold is a temporary miss, removed before events or solving.
        let absent = Manifold {
            pair: pairs[0].ids,
            normal: Vec3::ZERO,
            len: 0,
            points: [super::Point::default(); 4],
            index: 0,
            friction: 0.,
            reusable: false,
        };
        if all_reset
            && pairs.len() >= 16_384
            && let Some(team) = workers.filter(|w| w.parallelism().get() > 1)
        {
            return self.collect_active(previous, meshes, dt, limit, team, absent);
        }
        if pairs.len() > limit {
            self.next.manifolds.clear();
            self.next.manifolds.extend_from_slice(previous);
            return self.narrow::<true>(meshes, dt, limit, workers);
        }
        let contacts = &mut self.next.manifolds;
        contacts.resize(pairs.len(), absent);
        let pending = &mut self.pending;
        pending.resize(pairs.len(), 0);
        let fill = |start: usize, chunk: &mut [Manifold], history: &mut [usize]| {
            let matches = super::match_history(&pairs[start..], previous);
            for ((m, index), (pair, source)) in chunk.iter_mut().zip(history).zip(matches) {
                let old = previous.get(source);
                if !all_reset {
                    *index = source;
                    if let Some(same) = old.filter(|p| p.reusable && super::at_rest(slots, p.pair))
                    {
                        *m = *same;
                        continue;
                    }
                }
                let [a, b] = pair.ids.map(|k| slots[k.slot].as_ref().unwrap());
                if let Some(mut new) = super::create::<true>(pair, a, b, meshes, dt, old) {
                    new.reusable = !all_reset
                        && super::at_rest(slots, pair.ids)
                        && old.is_some_and(|p| new.history_matches(p));
                    *m = new;
                } else {
                    m.len = 0;
                }
            }
        };
        if let Some(team) = workers.filter(|w| w.parallelism().get() > 1 && pairs.len() >= 64) {
            team.with(|j| {
                j.scope(|s| {
                    let grain = contacts.len().div_ceil(2 * s.parallelism().get()).max(32);
                    let mut parts = contacts
                        .chunks_mut(grain)
                        .zip(pending.chunks_mut(grain))
                        .enumerate();
                    let (_, (first, head)) = parts.next().unwrap();
                    for (i, (slice, history)) in parts {
                        s.spawn(move || fill(i * grain, slice, history));
                    }
                    fill(0, first, head)
                })
            });
        } else {
            fill(0, contacts, pending);
        }
        if all_reset {
            contacts.retain(|m| m.len != 0);
            return Ok(());
        }
        let mut cursor = 0;
        let slots = &mut self.next.slots;
        contacts.retain(|m| {
            let new = pending[cursor] == usize::MAX;
            cursor += 1;
            if m.len == 0 {
                return false;
            }
            if new {
                slots[m.pair[0].slot].as_mut().unwrap().awake();
            }
            true
        });
        Ok(())
    }
}
