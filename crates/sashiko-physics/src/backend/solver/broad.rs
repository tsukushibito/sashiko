//! Conservative body pairs for the translating substep. Cached pairs are
//! only a search accelerator: the current swept bounds, mesh triangles,
//! ordering and capacity checks are the same on a hit and on a miss.
use super::{Arc, Body, Limit, Mesh, Pair, PhysicsError, SKIN, Tree, Vec3, query, reserved};
use crate::backend::{Bounds, PhysicsCapacity};

#[derive(Clone, Copy)]
struct Region {
    swept: Bounds,
    stationary: bool,
    // Only contacts against fixed geometry use the angular margin.
    rotation: f32,
    escaped: bool,
    envelope: Bounds,
}

pub(in crate::backend) struct BroadPhase {
    tree: Tree,
    regions: Vec<Region>,
    candidates: Vec<[usize; 2]>,
    cached: bool,
    limits: Vec<Bounds>,
}

impl BroadPhase {
    pub(super) fn prepare(cap: PhysicsCapacity) -> Result<Self, PhysicsError> {
        Ok(Self {
            tree: Tree::prepare(cap.bodies)?,
            regions: reserved(cap.bodies)?,
            // The padded list includes near misses. Allow extra room
            // for those, without charging them to the swept-pair limit.
            candidates: reserved(cap.pairs.checked_mul(2).ok_or(PhysicsError::Allocation)?)?,
            cached: false,
            limits: reserved(cap.bodies)?,
        })
    }

    pub(super) fn tree(&self) -> &Tree {
        &self.tree
    }

    pub(super) fn reorder(&mut self, source: &Tree) {
        self.tree.copy_topology(source);
    }

    pub(super) fn reset(&mut self) {
        self.cached = false;
    }

    pub(super) fn rebuild(&mut self, slots: &[Option<Body>]) {
        self.tree.rebuild(
            slots
                .iter()
                .enumerate()
                .filter_map(|(i, s)| s.map(|b| (i, b.bounds()))),
        );
        self.cached = false;
    }

    // All exact candidates must be box contacts. A padded pair may
    // also be absent from the constraint graph if we can keep its sweeps
    // separated. Tighter limits apply only to a speculative whole tick,
    // leaving the broad-phase cache useful on a miss.
    pub(super) fn plan(&mut self, contacts: usize, meshes: &[Option<Arc<Mesh>>]) -> bool {
        if !self.cached || self.candidates.iter().any(|&[_, j]| meshes[j].is_some()) {
            return false;
        }
        self.limits.clear();
        if self.candidates.len() == contacts {
            return true;
        }
        self.limits.extend(self.regions.iter().map(|r| r.envelope));
        for &[i, j] in &self.candidates {
            let a = self.regions[i].swept;
            let b = self.regions[j].swept;
            if a.expanded(SKIN).overlaps(b)
                || !self.limits[i].expanded(SKIN).overlaps(self.limits[j])
            {
                continue;
            }
            // Split the free gap, leaving 10% for rounding. Require
            // actual separation after applying the same skin as collect.
            let [u, v] = self.limits.get_disjoint_mut([i, j]).unwrap();
            for k in 0..3 {
                if a.hi[k] + SKIN < b.lo[k] {
                    let d = (b.lo[k] - a.hi[k] - SKIN).max(0.) * 0.45;
                    u.hi[k] = u.hi[k].min(a.hi[k] + d);
                    v.lo[k] = v.lo[k].max(b.lo[k] - d);
                    break;
                }
                if a.lo[k] - SKIN > b.hi[k] {
                    let d = (a.lo[k] - b.hi[k] - SKIN).max(0.) * 0.45;
                    u.lo[k] = u.lo[k].max(a.lo[k] - d);
                    v.hi[k] = v.hi[k].min(b.hi[k] + d);
                    break;
                }
            }
            if u.expanded(SKIN).overlaps(*v) {
                return false;
            }
        }
        true
    }

    // A few moving boxes may leave their envelopes while most
    // contacts are asleep. Refit only the search regions, and prove
    // that every new neighbour is already in the isolated plan.
    pub(super) fn renew(
        &mut self,
        slots: &[Option<Body>],
        pairs: &[Pair],
        pending: &[usize],
        dt: f32,
    ) -> bool {
        if pending.len() * 8 > pairs.len() || !self.limits.is_empty() {
            return false;
        }
        for &index in pending {
            let i = pairs[index].ids[0].slot;
            let b = slots[i].as_ref().unwrap();
            let r = &mut self.regions[i];
            r.stationary = false;
            r.swept = b.bounds().swept(b.velocity * dt);
            r.rotation = super::angular_reach(b, dt);
            r.envelope = envelope(b, r.swept.expanded(r.rotation), dt);
        }
        // Either endpoint can own the skin in stable key order. Pad
        // both here. A false positive only abandons the speculation.
        self.tree
            .refit(|i| Some(self.regions[i].envelope.expanded(SKIN)));
        for &index in pending {
            let [a, b] = pairs[index].ids;
            let area = self.regions[a.slot].envelope.expanded(SKIN);
            if self.tree.query(area).any(|i| i != a.slot && i != b.slot) {
                self.cached = false;
                return false;
            }
        }
        true
    }

    pub(super) fn sweep(&self, body: &Body, dt: f32) -> Option<Bounds> {
        let r = &self.regions[body.key.slot];
        if !body.dynamic() {
            return Some(r.swept);
        }
        let swept = body.bounds().swept(body.velocity * dt);
        let limit = self
            .limits
            .get(body.key.slot)
            .copied()
            .unwrap_or(r.envelope);
        let support = swept.expanded(super::angular_reach(body, dt));
        contains(limit, support).then_some(support)
    }

    pub(super) fn retained(&self, a: &Body, b: &Body, dt: f32) -> bool {
        match (self.sweep(a, dt), self.sweep(b, dt)) {
            (Some(x), Some(y)) => x.expanded(SKIN).overlaps(y),
            _ => false,
        }
    }

    // Parallel searches write to disjoint pieces of the prepared pair
    // budget. A skewed partition can run out before the global budget
    // does. Discard those partial ranges and retry the ordinary search.
    fn partition(
        &mut self,
        slots: &[Option<Body>],
        limit: usize,
        team: &super::SharedJobs,
    ) -> bool {
        let mut counts = [0usize; 32];
        let n = (team.parallelism().get() * 2)
            .min(counts.len())
            .min(slots.len() / 128)
            .min(limit / 128);
        if n < 2 {
            return false;
        }
        let counts = &mut counts[..n];
        let width = slots.len().div_ceil(n);
        let capacity = (limit / n).min(width * 16);
        let tree = &self.tree;
        let regions = &self.regions;
        let candidates = &mut self.candidates;
        candidates.resize(n * capacity, [0; 2]);
        let key = |pair: &[usize; 2]| pair.map(|i| slots[i].as_ref().unwrap().key);
        team.with(|jobs| {
            jobs.scope(|scope| {
                for ((range, out), len) in slots
                    .chunks(width)
                    .zip(candidates.chunks_mut(capacity))
                    .zip(&mut *counts)
                {
                    scope.spawn(move || {
                        let mut used = 0;
                        let fits = visit(tree, slots, range, regions, |pair| {
                            if used == out.len() {
                                return false;
                            }
                            out[used] = pair;
                            used += 1;
                            true
                        });
                        if fits {
                            out[..used].sort_unstable_by_key(key);
                            *len = used;
                        } else {
                            *len = usize::MAX;
                        }
                    });
                }
            })
        });
        let mut end = 0;
        // Reused slots can break global order between sorted ranges.
        let mut ordered = true;
        for (k, &count) in counts.iter().enumerate() {
            if count == usize::MAX {
                return false;
            }
            if count == 0 {
                continue;
            }
            let start = k * capacity;
            if end > 0 && key(&candidates[end - 1]) > key(&candidates[start]) {
                ordered = false;
            }
            candidates.copy_within(start..start + count, end);
            end += count;
        }
        candidates.truncate(end);
        if !ordered {
            candidates.sort_unstable_by_key(key);
        }
        true
    }

    // A few fast boxes need new envelopes sooner than their neighbours.
    // Find all incident pairs for just those boxes. Use the real pair
    // buffer as scratch until exact filtering starts; fall back to the
    // full search if this intermediate list would exhaust it.
    fn update(
        &mut self,
        slots: &[Option<Body>],
        dt: f32,
        replacements: &mut Vec<Pair>,
        limit: usize,
    ) -> bool {
        for b in slots.iter().flatten() {
            let region = &mut self.regions[b.key.slot];
            if region.escaped {
                if !b.dynamic() {
                    return false;
                }
                region.envelope = envelope(b, region.swept.expanded(region.rotation), dt);
            }
        }
        // Either endpoint can own the skin in canonical order. Expand
        // both to allow for asymmetric rounding. Within the changed set
        // only the lower key emits the pair.
        self.tree
            .refit(|i| Some(self.regions[i].envelope.expanded(SKIN)));
        replacements.clear();
        for a in slots.iter().flatten() {
            let source = a.key.slot;
            if !self.regions[source].escaped {
                continue;
            }
            let bounds = self.regions[source].envelope.expanded(SKIN);
            for j in self.tree.query(bounds) {
                if source == j {
                    continue;
                }
                let b = slots[j].as_ref().unwrap();
                let ids = if b.dynamic() && a.key > b.key {
                    if self.regions[j].escaped {
                        continue;
                    }
                    [b.key, a.key]
                } else {
                    [a.key, b.key]
                };
                if replacements.len() >= limit {
                    return false;
                }
                replacements.push(Pair { ids, index: 0 });
            }
        }
        // Old pairs between retained envelopes are still conservative.
        // Both runs are in stable body order. Merge backwards in place.
        let out = &mut self.candidates;
        out.retain(|&[i, j]| !self.regions[i].escaped && !self.regions[j].escaped);
        let mut a = out.len();
        let mut b = replacements.len();
        if a + b > limit * 2 {
            return false;
        }
        replacements.sort_unstable();
        out.resize(a + b, [0; 2]);
        // A few changed bodies can leave long runs of unaffected
        // neighbours between replacements. Move each such run together.
        // For dense updates a linear merge avoids repeated searches.
        let sparse = b <= a / 12;
        let keys = |pair: [usize; 2]| pair.map(|i| slots[i].as_ref().unwrap().key);
        while b > 0 {
            let insert = replacements[b - 1].ids;
            if sparse {
                let first = out[..a].partition_point(|&pair| keys(pair) < insert);
                if first < a {
                    out.copy_within(first..a, first + b);
                    a = first;
                }
            } else if a > 0 && keys(out[a - 1]) > insert {
                out[a + b - 1] = out[a - 1];
                a -= 1;
                continue;
            }
            b -= 1;
            out[a + b] = insert.map(|k| k.slot);
        }
        true
    }

    // Each cached pair can produce at most one exact pair when both
    // shapes are boxes. First mark the overlaps, then give each run its
    // exact output range. Skewed work cannot exhaust a local quota.
    fn filter_boxes(
        &self,
        slots: &[Option<Body>],
        pairs: &mut Vec<Pair>,
        masks: &mut Vec<usize>,
        limit: usize,
        team: &super::SharedJobs,
    ) -> Result<(), PhysicsError> {
        const BITS: usize = usize::BITS as usize;
        let input = &self.candidates;
        let regions = &self.regions;
        let key = |i: usize| slots[i].as_ref().unwrap().key;
        let mut counts = [0; 32];
        let ranges = (2 * team.parallelism().get())
            .min(counts.len())
            .min(input.len().div_ceil(2048));
        let words = input.len().div_ceil(BITS);
        let width = words.div_ceil(ranges);
        // The pending-index buffer is idle until the narrow phase. Even
        // the padded list has at most 2 * limit pairs, so these masks fit.
        masks.resize(words, 0);
        let mark = |start: usize, part: &mut [usize], count: &mut usize| {
            let mut n = 0;
            for (word, chunk) in part.iter_mut().zip(input[start..].chunks(BITS)) {
                let mut bits = 0;
                for (i, &pair) in chunk.iter().enumerate() {
                    bits |= usize::from(overlap(slots, regions, pair).is_some()) << i;
                }
                *word = bits;
                n += bits.count_ones() as usize;
            }
            *count = n;
        };
        // Visit set bits in ascending order, preserving the stable pair
        // order across word and job boundaries.
        let emit = |start: usize, part: &[usize], out: &mut [Pair]| {
            let mut output = out.iter_mut();
            for (i, &word) in part.iter().enumerate() {
                let mut bits = word;
                let base = start + i * BITS;
                while bits != 0 {
                    let j = base + bits.trailing_zeros() as usize;
                    *output.next().unwrap() = Pair {
                        ids: input[j].map(key),
                        index: 0,
                    };
                    bits &= bits - 1;
                }
            }
        };
        team.with(|jobs| {
            jobs.batch(|batch| {
                batch.scope(|s| {
                    let mut parts = masks.chunks_mut(width).zip(&mut counts);
                    let (first, n) = parts.next().unwrap();
                    for (i, (part, count)) in parts.enumerate() {
                        let mark = &mark;
                        s.spawn(move || mark((i + 1) * width * BITS, part, count));
                    }
                    mark(0, first, n);
                });
                let total = counts.iter().sum();
                if total > limit {
                    return Err(PhysicsError::Capacity(Limit::Pairs));
                }
                pairs.resize(
                    total,
                    Pair {
                        ids: input[0].map(key),
                        index: 0,
                    },
                );
                batch.scope(|s| {
                    let mut rest = pairs.as_mut_slice();
                    for (i, (part, n)) in masks.chunks(width).zip(counts).enumerate() {
                        if n == 0 {
                            continue;
                        }
                        let (out, tail) = rest.split_at_mut(n);
                        rest = tail;
                        let emit = &emit;
                        s.spawn(move || emit(i * width * BITS, part, out));
                    }
                });
                Ok(())
            })
        })
    }

    pub(super) fn collect(
        &mut self,
        slots: &[Option<Body>],
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        (pairs, masks): (&mut Vec<Pair>, &mut Vec<usize>),
        limit: usize,
        workers: Option<&super::SharedJobs>,
    ) -> Result<(), PhysicsError> {
        let empty = Bounds::around(Vec3::ZERO, Vec3::ZERO);
        self.regions.resize(
            slots.len(),
            Region {
                swept: empty,
                envelope: empty,
                stationary: false,
                rotation: 0.,
                escaped: false,
            },
        );
        let mut escaped = 0;
        for b in slots.iter().flatten() {
            let r = &mut self.regions[b.key.slot];
            r.escaped = false;
            let stationary = b.target.is_none() && (!b.dynamic() || b.quiet >= super::SLEEP);
            if self.cached && stationary && r.stationary {
                continue;
            }
            r.stationary = stationary;
            r.swept = b.bounds().swept(b.velocity * dt);
            r.rotation = super::angular_reach(b, dt);
            if self.cached && !contains(r.envelope, r.swept.expanded(r.rotation)) {
                r.escaped = true;
                escaped += 1;
            }
        }
        if self.cached && escaped != 0 {
            self.cached = escaped <= slots.len() / 16 && self.update(slots, dt, pairs, limit);
        }
        if !self.cached {
            // Pad the broad phase only. Bodies of very different scales
            // share a tree, so size the margin relative to each body.
            for b in slots.iter().flatten() {
                let r = &mut self.regions[b.key.slot];
                r.envelope = envelope(b, r.swept.expanded(r.rotation), dt);
            }
            self.tree.refit(|i| Some(self.regions[i].envelope));
            if let Some(team) = workers.filter(|w| w.parallelism().get() > 1 && slots.len() >= 512)
                && self.partition(slots, limit * 2, team)
            {
                self.cached = true;
            } else {
                self.candidates.clear();
                self.cached = visit(&self.tree, slots, slots, &self.regions, |pair| {
                    if self.candidates.len() == limit * 2 {
                        return false;
                    }
                    self.candidates.push(pair);
                    true
                });
                // Slot numbers can be recycled. Sort the padded body pairs once
                // by stable key. Exact filtering can then only remove entries.
                if self.cached {
                    self.candidates
                        .sort_unstable_by_key(|pair| pair.map(|i| slots[i].as_ref().unwrap().key));
                }
            }
        }
        // A triangle mesh may expand a single body pair into many
        // exact pairs. Retain the per-triangle path for these scenes.
        if self.cached
            && self.candidates.len() >= 8192
            && let Some(team) = workers.filter(|t| t.parallelism().get() > 1)
            && meshes.iter().all(Option::is_none)
        {
            return self.filter_boxes(slots, pairs, masks, limit, team);
        }
        pairs.clear();
        let regions = &self.regions;
        let mut emit = |[i, j]: [usize; 2]| {
            let Some(swept) = overlap(slots, regions, [i, j]) else {
                return true;
            };
            let a = slots[i].as_ref().unwrap();
            let b = slots[j].as_ref().unwrap();
            let start = pairs.len();
            let mut add = |index| {
                if pairs.len() == limit {
                    return false;
                }
                pairs.push(Pair {
                    ids: [a.key, b.key],
                    index,
                });
                true
            };
            if meshes[j].is_none() {
                return add(0);
            }
            // Mesh-local triangles are anchored at the initial pose.
            let bounds = if b.target.is_some() {
                swept.swept(-b.velocity * dt)
            } else {
                swept
            };
            if !query::visit_shape(b, meshes[j].as_deref(), bounds, |index, _| add(index)) {
                return false;
            }
            if self.cached {
                pairs[start..].sort_unstable_by_key(|p| p.index);
            }
            true
        };
        // Extra padding can exceed the provisional cache budget. Stream
        // those candidates directly; only a real pair consumes capacity.
        let fits = if self.cached {
            self.candidates.iter().copied().all(&mut emit)
        } else {
            visit(&self.tree, slots, slots, regions, emit)
        };
        if !fits {
            return Err(PhysicsError::Capacity(Limit::Pairs));
        }
        if !self.cached {
            pairs.sort_unstable();
        }
        Ok(())
    }
}

#[inline]
fn overlap(slots: &[Option<Body>], regions: &[Region], [i, j]: [usize; 2]) -> Option<Bounds> {
    let mut sweep = regions[i].swept;
    let rotation = regions[i].rotation;
    if rotation > 0. && !slots[j].as_ref().unwrap().dynamic() {
        sweep = sweep.expanded(rotation);
    }
    let swept = sweep.expanded(SKIN);
    swept.overlaps(regions[j].swept).then_some(swept)
}

fn envelope(b: &Body, swept: Bounds, dt: f32) -> Bounds {
    let half = swept.half();
    if b.dynamic() {
        let h = half.x().min(half.y()).min(half.z());
        let speed = b
            .velocity
            .x()
            .abs()
            .max(b.velocity.y().abs())
            .max(b.velocity.z().abs());
        // A rotating footprint is less predictable. Limit
        // lookahead there to avoid adding unrelated neighbours.
        let reach = if b.spin == Vec3::ZERO { 1.4 } else { 0.6 };
        // Keep at least a few ticks for fast bodies so a
        // single outlier need not invalidate the tree on every
        // substep. Extra pairs can still fall back to streaming.
        let forecast = if speed > 0. {
            (dt * 96.).min((h * reach / speed).max(dt * 12.))
        } else {
            0.
        };
        swept.expanded(h * 0.15).swept(b.velocity * forecast)
    } else {
        swept
    }
}

fn contains(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|i| a.lo[i] <= b.lo[i] && a.hi[i] >= b.hi[i])
}

fn visit(
    tree: &Tree,
    slots: &[Option<Body>],
    sources: &[Option<Body>],
    regions: &[Region],
    mut accept: impl FnMut([usize; 2]) -> bool,
) -> bool {
    for a in sources.iter().flatten().filter(|b| b.dynamic()) {
        let i = a.key.slot;
        for j in tree.query(regions[i].envelope.expanded(SKIN)) {
            let b = slots[j].as_ref().unwrap();
            if (!b.dynamic() || a.key < b.key) && !accept([i, j]) {
                return false;
            }
        }
    }
    true
}
