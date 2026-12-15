//! Fixed-step CPU solver. Jobs own disjoint output ranges and solve
//! independent rigid bodies or complete islands. Publication, contact events
//! and constraint order inside an island are independent of scheduling.
use super::{
    Arc, Body, BodyKey, ContactChange, ContactEvent, Limit, Mesh, PhysicsCapacity, PhysicsError,
    PhysicsWorld, SharedJobs, State, Tree, Vec3, contacts,
    geometry::{Frame, Primitive, finite, length, unit},
    query, reserved, sat,
};
use sashiko_math::Rotation3;

mod broad;
mod compact;
mod groups;
mod impulse;
mod overrides;
mod packed;
mod persistent;
mod planar;
mod single;
mod temporal;

const SKIN: f32 = 0.001;
const PATCH_DEPTH: f32 = SKIN * 10.;
const SUBSTEPS: u16 = 2;
pub(super) const EVENTS_PER_CONTACT: usize = 2 * SUBSTEPS as usize;
pub(super) fn valid_timestep(dt: f32) -> bool {
    (dt / f32::from(SUBSTEPS)).is_normal()
}
pub(super) const SLEEP: u16 = 60 * SUBSTEPS;
const ITERATIONS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Pair {
    ids: [BodyKey; 2],
    index: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Point {
    pub arms: [Vec3; 2],
    pub normal_impulse: f32,
    pub rebound: f32,
    pub friction_impulse: Vec3,
    // A sleeping contact can wake after switching solvers. Keep its signed
    // separation and requested normal velocity in their respective units.
    // Both values are derived from geometry on restore.
    pub gap: f32,
    pub target: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Manifold {
    pub pair: [BodyKey; 2],
    pub index: usize,
    pub normal: Vec3,
    pub friction: f32,
    pub points: [Point; 4],
    pub len: usize,
    // Derived rather than serialized. True only after recomputing this
    // contact at rest no longer changes any warm-start input.
    pub reusable: bool,
}

impl Manifold {
    fn history_matches(&self, old: &Self) -> bool {
        let bits = |v: Vec3| v.to_array().map(f32::to_bits);
        self.len == old.len
            && bits(self.normal) == bits(old.normal)
            && self.points[..self.len]
                .iter()
                .zip(&old.points)
                .all(|(p, q)| {
                    p.arms.map(bits) == q.arms.map(bits)
                        && p.gap.to_bits() == q.gap.to_bits()
                        && p.target.to_bits() == q.target.to_bits()
                        && p.normal_impulse.to_bits() == q.normal_impulse.to_bits()
                        && p.rebound.to_bits() == q.rebound.to_bits()
                        && bits(p.friction_impulse) == bits(q.friction_impulse)
                })
    }

    fn key(&self) -> Pair {
        Pair {
            ids: self.pair,
            index: self.index,
        }
    }
}

#[derive(Clone, Copy)]
struct Island {
    parent: usize,
    quiet: u16,
    // One candidate against an immovable body can be solved in isolation.
    links: u8,
    local: usize,
}

#[derive(Clone, Copy)]
struct Hit {
    contact: Manifold,
    body: Option<Body>,
    began: bool,
}

impl Hit {
    fn apply_to(&self, slots: &mut [Option<Body>]) {
        let body = slots[self.contact.pair[0].slot].as_mut().unwrap();
        if let Some(update) = self.body {
            *body = update;
        } else if self.began {
            body.awake();
        }
    }
}

pub(super) struct Workspace {
    next: State,
    broad: broad::BroadPhase,
    pairs: Vec<Pair>,
    hits: Vec<Option<Hit>>,
    pending: Vec<usize>,
    coupled: Vec<usize>,
    groups: groups::Groups,
    graph: temporal::Graph,
    overrides: overrides::Index,
    reusable_groups: bool,
    plan: Option<persistent::Plan>,
    touching: Vec<[BodyKey; 2]>,
    islands: Vec<Island>,
    drifting: Vec<usize>,
}

impl Workspace {
    pub fn prepare(cap: PhysicsCapacity) -> Result<Self, PhysicsError> {
        Ok(Self {
            next: State::prepare(cap)?,
            broad: broad::BroadPhase::prepare(cap)?,
            pairs: reserved(cap.pairs)?,
            hits: reserved(cap.pairs)?,
            pending: reserved(cap.pairs)?,
            coupled: reserved(cap.contacts)?,
            groups: groups::Groups::prepare(cap)?,
            graph: temporal::Graph::prepare(cap)?,
            overrides: overrides::Index::prepare(cap)?,
            reusable_groups: false,
            plan: None,
            touching: reserved(cap.contacts)?,
            islands: reserved(cap.bodies)?,
            drifting: reserved(cap.bodies)?,
        })
    }

    pub(super) fn reorder(&mut self, tree: &Tree) {
        self.broad.reorder(tree);
    }

    pub(super) fn reset(&mut self) {
        self.broad.reset();
        self.invalidate();
    }

    pub(super) fn invalidate(&mut self) {
        self.overrides.reset();
        self.plan = None;
        self.reusable_groups = false;
    }

    pub(super) fn override_velocity(&mut self, state: &mut State, key: BodyKey) {
        self.overrides.clear_motion(state, key);
    }

    // Saturation is sufficient: only zero, one and multiple constraints
    // are distinguished. A joint always excludes the single-contact solver.
    fn index_links<const TEMP: bool>(&mut self) {
        self.reusable_groups = false;
        self.islands.clear();
        self.islands
            .extend(self.next.slots.iter().enumerate().map(|(i, _)| Island {
                parent: i,
                quiet: SLEEP,
                links: 0,
                local: usize::MAX,
            }));
        if TEMP {
            return;
        }
        for p in &self.pairs {
            for k in p.ids {
                let n = &mut self.islands[k.slot].links;
                *n = n.saturating_add(1);
            }
        }
        for j in &self.next.joints {
            for k in j.pair {
                self.islands[k.slot].links = u8::MAX;
            }
        }
    }

    fn narrow<const TEMP: bool>(
        &mut self,
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        limit: usize,
        workers: Option<&SharedJobs>,
    ) -> Result<(), PhysicsError> {
        let slots = &self.next.slots;
        let pairs = &self.pairs;
        let previous = &self.next.manifolds;
        // The common case preserves the sorted contact list. Compact
        // awake work, leaving stable sleeping patches in their own slots.
        let aligned =
            previous.len() == pairs.len() && previous.iter().zip(pairs).all(|(m, p)| m.key() == *p);
        let generate = |slots: &[Option<Body>], pair: Pair, old: Option<&Manifold>| {
            let [a, b] = pair.ids.map(|key| slots[key.slot].as_ref().unwrap());

            let mut contact = create::<TEMP>(pair, a, b, meshes, dt, old)?;
            contact.reusable =
                at_rest(slots, pair.ids) && old.is_some_and(|m| contact.history_matches(m));
            // This dynamic body cannot participate in any other constraint
            // in this substep. A shared floor has prescribed motion only.
            let body = if !TEMP && self.islands[a.key.slot].links == 1 && !b.dynamic() {
                let mut a = *a;
                if old.is_none() {
                    a.awake();
                }
                single::solve(&mut a, b, &mut contact);
                Some(a)
            } else {
                None
            };
            Some(Hit {
                contact,
                body,
                began: old.is_none(),
            })
        };
        // An aligned list can retain sleeping patches in place. For a
        // large changed list, avoid scanning and copying every hit on
        // the host, including when only a subset fits the contact limit.
        if !aligned
            && pairs.len() >= 2_048
            && let Some(team) = workers.filter(|w| w.parallelism().get() > 1)
        {
            return team.with(|jobs| {
                jobs.batch(|batch| {
                    let runs = compact::Runs::collect(
                        batch,
                        &mut self.hits,
                        &mut self.pending,
                        pairs,
                        &self.next.manifolds,
                        |pair, old| generate(&self.next.slots, pair, old),
                    );
                    runs.publish(batch, &mut self.next, limit)
                })
            });
        }
        let pending = &mut self.pending;
        pending.clear();
        if aligned {
            for (i, m) in previous.iter().enumerate() {
                if !(m.reusable && at_rest(slots, m.pair)) {
                    pending.push(i);
                }
            }
        } else {
            pending.extend(match_history(pairs, previous).map(|(_, index)| index));
        }
        let find = |k: usize| {
            let i = if aligned { pending[k] } else { k };
            generate(slots, pairs[i], previous.get(pending[k]))
        };
        self.hits.resize(pending.len(), None);
        dispatch(&mut self.hits, workers, find);
        let hits = &self.hits;
        let mut publish = |hit: &Hit| hit.apply_to(&mut self.next.slots);
        let contacts = &mut self.next.manifolds;
        if aligned && hits.iter().all(Option::is_some) {
            for (&index, hit) in pending.iter().zip(hits.iter().flatten()) {
                publish(hit);
                contacts[index] = hit.contact;
            }
        } else if aligned {
            // Omitted entries are stable. An updated candidate may have
            // separated, so compact in place without disturbing pair order.
            let mut changes = pending.iter().copied().zip(&self.hits).peekable();
            let mut keys = 0..pairs.len();
            contacts.retain_mut(|m| {
                let i = keys.next().unwrap();
                if let Some((_, hit)) = changes.next_if(|(k, _)| *k == i) {
                    let Some(hit) = hit else {
                        return false;
                    };
                    publish(hit);
                    *m = hit.contact;
                }
                true
            });
        } else {
            contacts.clear();
            for hit in self.hits.iter().flatten() {
                if contacts.len() == limit {
                    return Err(PhysicsError::Capacity(Limit::Contacts));
                }
                publish(hit);
                contacts.push(hit.contact);
            }
        }
        Ok(())
    }

    // Do not merge islands through an immovable support. Independent
    // contacts already solved during the narrow phase have no shared body.
    fn connect<const TEMP: bool>(&mut self) {
        let slots = &self.next.slots;
        self.coupled.clear();
        for (i, m) in self.next.manifolds.iter().enumerate() {
            if TEMP
                || self.islands[m.pair[0].slot].links != 1
                || slots[m.pair[1].slot].unwrap().dynamic()
            {
                self.coupled.push(i);
            }
        }
        if !TEMP && self.coupled.is_empty() && self.next.joints.is_empty() {
            return;
        }
        let mut merge = |[a, b]: [BodyKey; 2]| {
            if !slots[a.slot].unwrap().dynamic() || !slots[b.slot].unwrap().dynamic() {
                return;
            }
            let i = root(&mut self.islands, a.slot);
            let j = root(&mut self.islands, b.slot);
            self.islands[i.max(j)].parent = i.min(j);
        };
        for &i in &self.coupled {
            merge(self.next.manifolds[i].pair);
        }
        for j in &self.next.joints {
            merge(j.pair);
        }
        for b in slots.iter().flatten().filter(|b| b.dynamic()) {
            let i = root(&mut self.islands, b.key.slot);
            self.islands[i].quiet = self.islands[i].quiet.min(b.quiet);
        }
        for b in self.next.slots.iter_mut().flatten().filter(|b| b.dynamic()) {
            let i = root(&mut self.islands, b.key.slot);
            self.islands[b.key.slot].parent = i;
            b.quiet = self.islands[i].quiet;
        }
        self.coupled.retain(|&i| {
            self.next.slots[self.next.manifolds[i].pair[0].slot]
                .unwrap()
                .quiet
                < SLEEP
        });
    }

    fn gravity(&mut self, step: Vec3) -> Result<(), PhysicsError> {
        for b in self
            .next
            .slots
            .iter_mut()
            .flatten()
            .filter(|b| b.dynamic() && b.quiet < SLEEP)
        {
            b.velocity += step;
            if !finite(b.velocity) {
                return Err(PhysicsError::NumericalFailure);
            }
        }

        Ok(())
    }
    fn integrate_free_bodies(&mut self, dt: f32) -> Result<(), PhysicsError> {
        for b in self
            .next
            .slots
            .iter_mut()
            .flatten()
            .filter(|b| b.dynamic() && b.quiet < SLEEP)
        {
            if self.islands[b.key.slot].local == usize::MAX {
                let moving = advance_body(b, dt)?;
                rest(b, if moving { 0 } else { b.quiet });
            }
        }
        Ok(())
    }
}

// Both inputs are ordered. One initial search per range lets independent
// jobs merge their candidates with the previous tick's contacts. A
// missing index marks a new candidate, even if it reuses an old slot.
fn match_history<'a>(
    pairs: &'a [Pair],
    previous: &'a [Manifold],
) -> impl Iterator<Item = (Pair, usize)> + 'a {
    let mut cursor = pairs
        .first()
        .map_or(0, |first| previous.partition_point(|m| m.key() < *first));
    pairs.iter().map(move |&pair| {
        while previous.get(cursor).is_some_and(|m| m.key() < pair) {
            cursor += 1;
        }
        let matched = previous.get(cursor).is_some_and(|m| m.key() == pair);
        (pair, if matched { cursor } else { usize::MAX })
    })
}

fn transitions(
    contacts: &[Manifold],
    old: &mut Vec<[BodyKey; 2]>,
    new: &mut Vec<[BodyKey; 2]>,
    events: &mut Vec<ContactEvent>,
) {
    if old.len() == contacts.len() && old.iter().zip(contacts).all(|(pair, m)| *pair == m.pair) {
        return;
    }
    new.clear();
    for m in contacts {
        if new.last() != Some(&m.pair) {
            new.push(m.pair);
        }
    }
    if old == new {
        return;
    }
    for (pairs, other, change) in [
        (&*old, &*new, ContactChange::Ended),
        (&*new, &*old, ContactChange::Began),
    ] {
        let mut remaining = other.as_slice();
        for &pair in pairs {
            while remaining.first().is_some_and(|p| *p < pair) {
                remaining = &remaining[1..];
            }
            if remaining.first() != Some(&pair) {
                events.push(ContactEvent { pair, change });
            }
        }
    }
    std::mem::swap(old, new);
}

fn dispatch(
    hits: &mut [Option<Hit>],
    workers: Option<&SharedJobs>,
    find: impl Fn(usize) -> Option<Hit> + Send + Sync,
) {
    if let Some(team) = workers.filter(|team| team.parallelism().get() > 1 && hits.len() >= 64) {
        team.with(|jobs| {
            jobs.scope(|s| {
                s.for_each_chunk_mut(hits, 8.try_into().unwrap(), |start, chunk| {
                    for (offset, hit) in chunk.iter_mut().enumerate() {
                        *hit = find(start + offset);
                    }
                });
            })
        });
    } else {
        for (i, hit) in hits.iter_mut().enumerate() {
            *hit = find(i);
        }
    }
}

fn advance_body(b: &mut Body, dt: f32) -> Result<bool, PhysicsError> {
    b.pose.translation += b.velocity * dt;
    if !finite(b.pose.translation) || !finite(b.spin) {
        return Err(PhysicsError::NumericalFailure);
    }
    if b.spin != Vec3::ZERO {
        b.pose.rotation = advance(b.pose.rotation, b.spin * (dt * 0.5))?;
    }
    let moving = b.velocity.dot(b.velocity) > 0.0001 || b.spin.dot(b.spin) > 0.0004;
    Ok(moving)
}

fn rest(b: &mut Body, quiet: u16) {
    b.quiet = (quiet + 1).min(SLEEP);
    if b.quiet >= SLEEP {
        b.spin = Vec3::ZERO;
        b.velocity = Vec3::ZERO;
    }
}

fn at_rest(slots: &[Option<Body>], [a, b]: [BodyKey; 2]) -> bool {
    let a = slots[a.slot].as_ref().unwrap();
    let b = slots[b.slot].as_ref().unwrap();
    a.quiet >= SLEEP && b.target.is_none() && (!b.dynamic() || b.quiet >= SLEEP)
}

fn root(islands: &mut [Island], mut i: usize) -> usize {
    while islands[i].parent != i {
        let parent = islands[i].parent;
        islands[i].parent = islands[parent].parent;
        i = islands[i].parent;
    }
    i
}

fn relative(a: &Body, b: &Body, [r, s]: [Vec3; 2]) -> Vec3 {
    (a.velocity + a.spin.cross(r)) - (b.velocity + b.spin.cross(s))
}

fn advance(q: Rotation3, half_angle: Vec3) -> Result<Rotation3, PhysicsError> {
    let [x, y, z, w] = <[f32; 4]>::from(q);
    let v = Vec3::new(x, y, z);
    let next = v + half_angle * w + half_angle.cross(v);
    let scalar = w - half_angle.dot(v);
    Rotation3::from_unnormalized([next.x(), next.y(), next.z(), scalar])
        .map_err(|_| PhysicsError::NumericalFailure)
}

fn separation_target(gap: f32, dt: f32) -> f32 {
    if gap > 0. {
        -(gap - SKIN * 0.5).max(0.) / dt
    } else {
        ((-gap - SKIN * 0.5) * 0.15 / dt).clamp(0., 3.)
    }
}

// Speculate on motion of a corner against an immovable support. The arc
// length from the initial angular speed covers the corner displacement for
// modest rotations. Large rotations are outside the translation CCD model.
// A short arc already fits inside the contact patch's ordinary depth.
fn angular_reach(b: &Body, dt: f32) -> f32 {
    let v = b.spin.dot(b.spin);
    if v == 0. {
        return 0.;
    }
    let super::Shape::Box(h) = b.shape else {
        return 0.;
    };
    let reach = length(h) * (v.sqrt() * dt).min(0.4);
    if reach > PATCH_DEPTH { reach } else { 0. }
}

fn collide(
    pair: Pair,
    a: &Body,
    b: &Body,
    meshes: &[Option<Arc<Mesh>>],
    dt: f32,
    old: Option<&Manifold>,
) -> Option<Manifold> {
    create::<false>(pair, a, b, meshes, dt, old)
}
fn create<const TEMP: bool>(
    pair: Pair,
    a: &Body,
    b: &Body,
    meshes: &[Option<Arc<Mesh>>],
    dt: f32,
    old: Option<&Manifold>,
) -> Option<Manifold> {
    let target = if let Some(mesh) = &meshes[b.key.slot] {
        Primitive::Triangle(mesh.triangles[pair.index].transformed(Frame::new(b.pose)))
    } else {
        Primitive::Box(b.cuboid())
    };
    let mut shape = a.cuboid();
    let delta = (a.velocity - b.velocity) * dt;
    let rotation = if b.dynamic() {
        0.
    } else {
        angular_reach(a, dt)
    };
    // Keep the linear sweep's feature whenever it hits. Otherwise a
    // rotating corner must actually be closing the gap to qualify.
    let (impact, angular) = match sat::cast(shape, delta, target, SKIN) {
        Some(hit) => (hit, false),
        None if rotation > 0. => (sat::cast(shape, delta, target, SKIN + rotation)?, true),
        None => return None,
    };
    let travel = delta * impact.time;
    shape.frame.center += travel;
    let n = impact.axis.normal;
    // The vertex nearest the face can change during rotation. Keep
    // incident vertices within reach of the plane at the end of the step.
    let mut patch = contacts::patch(
        shape,
        target,
        n,
        impact.axis.feature,
        if rotation > 0. {
            PATCH_DEPTH + rotation + (travel.dot(n) - delta.dot(n)).max(0.)
        } else {
            PATCH_DEPTH
        },
        impact.axis.gap + travel.dot(n),
    );
    if angular
        && !patch.points[..patch.count].iter().any(|w| {
            let arm = w.point - shape.frame.center;
            let speed = (a.velocity + a.spin.cross(arm) - b.velocity).dot(n);
            w.gap - travel.dot(n) + speed * dt <= SKIN
        })
    {
        return None;
    }
    let translation_only = a.inv_inertia == Vec3::ZERO && b.inv_inertia == Vec3::ZERO;
    // All coplanar witnesses constrain the same translational speed.
    // A speculative bounce may be attached to one particular anchor;
    // keep the full matching step in that case.
    if translation_only
        && patch.count > 1
        && patch.points[1..patch.count]
            .iter()
            .all(|w| w.gap == patch.points[0].gap)
        && old.is_none_or(|m| m.points[..m.len].iter().all(|p| p.rebound == 0.))
    {
        patch.points[0] = patch.points[patch.count - 1];
        patch.count = 1;
    }
    let restitution = a.material.restitution.max(b.material.restitution);
    let mut points = [Point::default(); 4];
    let mut matched = 0u8;
    for (p, witness) in points.iter_mut().zip(&patch.points[..patch.count]) {
        let arms = [
            witness.point - shape.frame.center,
            witness.point - b.pose.translation,
        ];
        let gap = witness.gap - travel.dot(n);
        let speed = relative(a, b, arms).dot(n);
        let substep = if TEMP { dt / f32::from(SUBSTEPS) } else { dt };
        let mut target = separation_target(gap, substep);
        if !TEMP && speed < -0.7 && restitution > 0. {
            if gap <= SKIN {
                target = target.max(-speed * restitution);
            } else if speed < target {
                // A speculative constraint brakes to the impact point first.
                // Preserve the incident speed for the following contact.
                p.rebound = -speed * restitution;
            }
        }
        p.arms = arms;
        p.gap = gap;
        p.target = target;
        if let Some(cache) = old.filter(|m| m.normal.dot(n) > 0.98) {
            // Match each old anchor at most once. The previous world-space
            // offsets are translation invariant, including origin rebasing.
            let mut nearest = 0.02f32.powi(2);
            let mut index = None;
            for (i, last) in cache.points[..cache.len].iter().enumerate() {
                if matched & (1 << i) != 0 {
                    continue;
                }
                let d =
                    arms[0].distance_squared(last.arms[0]) + arms[1].distance_squared(last.arms[1]);
                if d < nearest {
                    nearest = d;
                    index = Some(i);
                }
            }
            if let Some(i) = index {
                matched |= 1 << i;
                if !TEMP && gap <= SKIN && speed <= 0. && cache.points[i].rebound > 0. {
                    p.target = p.target.max(cache.points[i].rebound);
                }
                p.normal_impulse = cache.points[i].normal_impulse;
                let f = cache.points[i].friction_impulse;
                // During sleep there is no new tangential motion. Repeated
                // projection onto the same plane can slowly round the cache
                // away even for completely immobile supports.
                p.friction_impulse = if a.quiet >= SLEEP
                    && (!b.dynamic() || b.quiet >= SLEEP)
                    && b.target.is_none()
                    && n == cache.normal
                {
                    f
                } else {
                    f - n * f.dot(n)
                };
            }
        }
    }
    // All points on a translation-only pair constrain the same degrees of
    // freedom. Keep just the tightest one, including on sloping triangles.
    let mut len = patch.count;
    if translation_only && len > 1 {
        let i = (0..len)
            .max_by(|&i, &j| points[i].target.total_cmp(&points[j].target))
            .unwrap();
        points.swap(0, i);
        len = 1;
    }
    Some(Manifold {
        pair: pair.ids,
        index: pair.index,
        normal: n,
        friction: (a.material.friction * b.material.friction).sqrt(),
        points,
        len,
        reusable: false,
    })
}

impl PhysicsWorld {
    /// Publish a whole fixed tick, or leave the last accepted state (including
    /// external impulses and its events) unchanged on failure.
    ///
    /// Integrate twice per tick. Contact geometry and events normally update
    /// at each substep. With many boxes spinning around multiple axes at
    /// modest speeds, one swept graph can cover the tick. In this case
    /// the second solve updates normal separation from point velocities.
    /// New contacts caused by rotation or deflection can be detected on the
    /// next tick. Prescribed motion, restitution and joints always use the
    /// per-substep path. Worker count never selects the solver.
    pub fn step(&mut self) -> Result<(), PhysicsError> {
        let tick = self
            .state
            .tick
            .checked_add(1)
            .ok_or(PhysicsError::Exhausted)?;
        if self.settled {
            self.state.tick = tick;
            self.state.events.clear();
            return Ok(());
        }
        let w = &mut self.work;
        w.overrides.reset();
        let cap = self.config.capacity;
        let dt = self.config.timestep / f32::from(SUBSTEPS);
        let temporal = temporal::eligible(&self.state, &self.config);
        if !temporal
            && w.try_tick(
                &mut self.state,
                &self.meshes,
                dt,
                self.config.gravity * dt,
                self.workers.as_ref(),
            )
        {
            self.state.tick = tick;
            self.state.events.clear();
            if tick.is_multiple_of(64) {
                self.reindex();
            } else {
                self.tree.refit(|i| {
                    let b = self.state.slots[i].as_ref().unwrap();
                    (b.dynamic() && b.quiet < SLEEP).then(|| b.bounds())
                });
            }
            return Ok(());
        }
        if self.dirty {
            w.reusable_groups = false;
            w.broad.rebuild(&self.state.slots);
        }
        if temporal
            && w.temporal_tick(
                &self.state,
                &self.meshes,
                &self.config,
                self.workers.as_ref(),
            )?
        {
            self.settled = false;
        } else {
            w.next.copy_from(&self.state);
            w.next.events.clear();
            let mut dormant = true;
            let mut platform = false;
            for b in w.next.slots.iter_mut().flatten() {
                dormant &= b.target.is_none() && (!b.dynamic() || b.quiet >= SLEEP);
                if let Some(target) = b.target {
                    platform = true;
                    b.velocity = (target - b.pose.translation) / self.config.timestep;
                }
            }
            for substep in 0..SUBSTEPS {
                w.gravity(self.config.gravity * dt)?;
                w.broad.collect(
                    &w.next.slots,
                    &self.meshes,
                    dt,
                    (&mut w.pairs, &mut w.pending),
                    cap.pairs,
                    self.workers.as_ref(),
                )?;
                if w.reusable_groups
                    && w.groups.refresh(
                        &mut w.next,
                        &w.pairs,
                        &self.meshes,
                        dt,
                        self.workers.as_ref(),
                    )
                {
                    dormant = false;
                } else {
                    w.index_links::<false>();
                    w.narrow::<false>(&self.meshes, dt, cap.contacts, self.workers.as_ref())?;
                    w.connect::<false>();
                    dormant = dormant
                        && !w
                            .next
                            .slots
                            .iter()
                            .flatten()
                            .any(|b| b.dynamic() && b.quiet < SLEEP);
                    w.groups.solve(
                        &mut w.next,
                        &mut w.islands,
                        &w.coupled,
                        dt,
                        self.workers.as_ref(),
                    )?;
                    w.reusable_groups = w.next.joints.is_empty()
                        && !w.coupled.is_empty()
                        && w.coupled.len() == w.pairs.len();
                }
                transitions(
                    &w.next.manifolds,
                    &mut w.next.touching,
                    &mut w.touching,
                    &mut w.next.events,
                );
                w.integrate_free_bodies(dt)?;
                for b in w.next.slots.iter_mut().flatten() {
                    if let Some(target) = b.target {
                        if substep + 1 == SUBSTEPS {
                            b.pose.translation = target;
                            b.target = None;
                            b.velocity = Vec3::ZERO;
                        } else {
                            b.pose.translation += b.velocity * dt;
                        }
                    }
                }
            }
            self.settled = dormant && w.next.manifolds.iter().all(|m| m.reusable);
            // A final free body can fall asleep without touching anything.
            // Let an ordinary tick establish the fixed point before keeping
            // an empty plan, or we would keep scanning the world at rest.
            if !platform
                && !self.dirty
                && (self.settled
                    || w.next
                        .slots
                        .iter()
                        .flatten()
                        .any(|b| b.dynamic() && b.quiet < SLEEP))
            {
                w.plan = w.plan_tick(&self.meshes);
            }
        }
        w.next.tick = tick;
        std::mem::swap(&mut w.next, &mut self.state);
        if self.dirty {
            self.synchronize();
        } else if tick.is_multiple_of(64) {
            self.reindex();
        } else {
            self.tree.refit(|i| {
                let old = w.next.slots[i].as_ref().unwrap();
                let current = self.state.slots[i].as_ref().unwrap();
                (old.pose != current.pose).then(|| current.bounds())
            });
        }
        Ok(())
    }
}
