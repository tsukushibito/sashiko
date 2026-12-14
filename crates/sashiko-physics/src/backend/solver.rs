//! Deterministically ordered sequential impulses. Jobs evaluate independent
//! narrow-phase pairs, never append to a shared output or update a shared body.
use super::{
    Arc, Body, BodyKey, ContactChange, ContactEvent, Limit, Mesh, PhysicsCapacity, PhysicsError,
    PhysicsWorld, SharedJobs, State, Tree, Vec3, contacts,
    geometry::{Frame, Primitive, finite, length, unit},
    query, reserved, sat,
};
use sashiko_math::Rotation3;

const SKIN: f32 = 0.001;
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
}

impl Manifold {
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
}

pub(super) struct Workspace {
    next: State,
    tree: Tree,
    pairs: Vec<Pair>,
    hits: Vec<Option<Manifold>>,
    previous: Vec<Manifold>,
    touching: Vec<[BodyKey; 2]>,
    islands: Vec<Island>,
}

impl Workspace {
    pub fn prepare(cap: PhysicsCapacity) -> Result<Self, PhysicsError> {
        Ok(Self {
            next: State::prepare(cap)?,
            tree: Tree::prepare(cap.bodies)?,
            pairs: reserved(cap.pairs)?,
            hits: reserved(cap.pairs)?,
            previous: reserved(cap.contacts)?,
            touching: reserved(cap.contacts)?,
            islands: reserved(cap.bodies)?,
        })
    }

    fn collect(
        &mut self,
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        limit: usize,
    ) -> Result<(), PhysicsError> {
        let slots = &self.next.slots;
        self.tree
            .rebuild(slots.iter().enumerate().filter_map(|(i, s)| {
                let body = s.as_ref()?;
                Some((i, body.bounds().swept(body.velocity * dt)))
            }));
        self.pairs.clear();
        for a in slots.iter().flatten().filter(|b| b.dynamic()) {
            let swept = a.bounds().swept(a.velocity * dt).expanded(SKIN);
            for i in self.tree.query(swept) {
                let b = slots[i].as_ref().unwrap();
                if b.dynamic() && a.key >= b.key {
                    continue;
                }
                // A mesh's tree is anchored at its start pose, so sweep in
                // the moving mesh's frame as well as in the top-level tree.
                let query_bounds = if b.target.is_some() {
                    swept.swept(-b.velocity * dt)
                } else {
                    swept
                };
                let done = query::visit_shape(b, meshes[i].as_deref(), query_bounds, |index, _| {
                    if self.pairs.len() == limit {
                        return false;
                    }
                    self.pairs.push(Pair {
                        ids: [a.key, b.key],
                        index,
                    });
                    true
                });
                if !done {
                    return Err(PhysicsError::Capacity(Limit::Pairs));
                }
            }
        }
        self.pairs.sort_unstable();
        Ok(())
    }

    fn narrow(
        &mut self,
        meshes: &[Option<Arc<Mesh>>],
        dt: f32,
        limit: usize,
        workers: Option<&SharedJobs>,
    ) -> Result<(), PhysicsError> {
        let slots = &self.next.slots;
        let pairs = &self.pairs;
        let previous = &self.next.manifolds;
        let find = |&pair: &Pair| {
            let [a, b] = pair.ids.map(|key| slots[key.slot].as_ref().unwrap());
            let target = if let Some(mesh) = &meshes[b.key.slot] {
                Primitive::Triangle(mesh.triangles[pair.index].transformed(Frame::new(b.pose)))
            } else {
                Primitive::Box(b.cuboid())
            };
            let old = previous
                .binary_search_by_key(&pair, Manifold::key)
                .ok()
                .map(|i| &previous[i]);
            collide(pair, a, b, target, dt, old)
        };
        self.hits.resize(pairs.len(), None);
        let hits = &mut self.hits;
        if let Some(team) = workers {
            team.with(|jobs| {
                jobs.scope(|s| {
                    s.for_each_chunk_mut(hits, 8.try_into().unwrap(), |start, chunk| {
                        for (hit, pair) in chunk.iter_mut().zip(&pairs[start..]) {
                            *hit = find(pair);
                        }
                    });
                })
            });
        } else {
            for (hit, pair) in hits.iter_mut().zip(pairs) {
                *hit = find(pair);
            }
        }
        self.previous.clear();
        for &m in self.hits.iter().flatten() {
            if self.previous.len() == limit {
                return Err(PhysicsError::Capacity(Limit::Contacts));
            }
            self.previous.push(m);
        }
        std::mem::swap(&mut self.previous, &mut self.next.manifolds);
        Ok(())
    }

    fn transitions(&mut self) {
        let old = &mut self.next.touching;
        let new = &mut self.touching;
        new.clear();
        for m in &self.next.manifolds {
            if new.last() != Some(&m.pair) {
                new.push(m.pair);
            }
        }
        for (pairs, other, change) in [
            (&*old, &*new, ContactChange::Ended),
            (&*new, &*old, ContactChange::Began),
        ] {
            for &pair in pairs {
                if other.binary_search(&pair).is_err() {
                    self.next.events.push(ContactEvent { pair, change });
                }
            }
        }
        std::mem::swap(old, new);
    }

    fn connect(&mut self) {
        self.islands.clear();
        self.islands
            .extend(self.next.slots.iter().enumerate().map(|(i, _)| Island {
                parent: i,
                quiet: SLEEP,
            }));
        let slots = &self.next.slots;
        let mut merge = |[a, b]: [BodyKey; 2]| {
            if !slots[a.slot].unwrap().dynamic() || !slots[b.slot].unwrap().dynamic() {
                return;
            }
            let i = root(&mut self.islands, a.slot);
            let j = root(&mut self.islands, b.slot);
            self.islands[i.max(j)].parent = i.min(j);
        };
        for m in &self.next.manifolds {
            merge(m.pair);
        }
        for j in &self.next.joints {
            merge(j.pair);
        }
        for b in slots.iter().flatten().filter(|b| b.dynamic()) {
            let i = root(&mut self.islands, b.key.slot);
            self.islands[i].quiet = self.islands[i].quiet.min(b.quiet);
        }
        for m in &self.next.manifolds {
            // Moving a static shape into an asleep body creates a new pair.
            if self
                .previous
                .binary_search_by_key(&m.key(), Manifold::key)
                .is_err()
            {
                let i = root(&mut self.islands, m.pair[0].slot);
                self.islands[i].quiet = 0;
            }
        }
        for b in self.next.slots.iter_mut().flatten().filter(|b| b.dynamic()) {
            let i = root(&mut self.islands, b.key.slot);
            b.quiet = self.islands[i].quiet;
        }
    }

    fn solve(&mut self, dt: f32) {
        let slots = &mut self.next.slots;
        for m in &self.next.manifolds {
            let (a, b) = get_pair(slots, m.pair);
            if a.quiet >= SLEEP {
                continue;
            }
            for p in &m.points[..m.len] {
                apply(
                    a,
                    b,
                    p.arms,
                    m.normal * p.normal_impulse + p.friction_impulse,
                );
            }
        }
        for j in &self.next.joints {
            let (a, b) = get_pair(slots, j.pair);
            if (a.dynamic() && a.quiet < SLEEP) || (b.dynamic() && b.quiet < SLEEP) {
                let n = unit(a.pose.translation - b.pose.translation).unwrap_or(Vec3::Y);
                apply(a, b, [Vec3::ZERO; 2], n * j.impulse);
            }
        }
        for _ in 0..ITERATIONS {
            for j in &mut self.next.joints {
                let (a, b) = get_pair(slots, j.pair);
                if (!a.dynamic() || a.quiet >= SLEEP) && (!b.dynamic() || b.quiet >= SLEEP) {
                    continue;
                }
                let v = a.pose.translation - b.pose.translation;
                let n = unit(v).unwrap_or(Vec3::Y);
                let approach = (a.velocity - b.velocity).dot(n);
                let lambda =
                    (0.2 * (j.distance - length(v)) / dt - approach) / (a.inv_mass + b.inv_mass);
                j.impulse += lambda;
                apply(a, b, [Vec3::ZERO; 2], n * lambda);
            }
            for m in &mut self.next.manifolds {
                let (a, b) = get_pair(slots, m.pair);
                if a.quiet >= SLEEP {
                    continue;
                }
                for p in &mut m.points[..m.len] {
                    let speed = relative(a, b, p.arms).dot(m.normal);
                    let lambda = (p.target - speed) * effective_mass(a, b, p.arms, m.normal);
                    let new = (p.normal_impulse + lambda).max(0.);
                    apply(a, b, p.arms, m.normal * (new - p.normal_impulse));
                    p.normal_impulse = new;
                    let v = relative(a, b, p.arms);
                    let tangent = v - m.normal * v.dot(m.normal);
                    let mut candidate = p.friction_impulse;
                    if let Some(t) = unit(tangent) {
                        candidate = candidate - tangent * effective_mass(a, b, p.arms, t);
                    }
                    let bound = new * m.friction;
                    let size = length(candidate);
                    if size > bound {
                        candidate = candidate * (bound / size);
                    }
                    apply(a, b, p.arms, candidate - p.friction_impulse);
                    p.friction_impulse = candidate;
                }
            }
        }
    }

    fn integrate(&mut self, dt: f32) -> Result<(), PhysicsError> {
        for b in self
            .next
            .slots
            .iter_mut()
            .flatten()
            .filter(|b| b.dynamic() && b.quiet < SLEEP)
        {
            b.pose.translation += b.velocity * dt;
            if !finite(b.pose.translation) || !finite(b.spin) {
                return Err(PhysicsError::NumericalFailure);
            }
            if b.spin != Vec3::ZERO {
                b.pose.rotation = advance(b.pose.rotation, b.spin * (dt * 0.5))?;
            }
            if b.velocity.dot(b.velocity) > 0.0001 || b.spin.dot(b.spin) > 0.0004 {
                let i = root(&mut self.islands, b.key.slot);
                self.islands[i].quiet = 0;
            }
        }
        for b in self.next.slots.iter_mut().flatten().filter(|b| b.dynamic()) {
            let i = root(&mut self.islands, b.key.slot);
            b.quiet = (self.islands[i].quiet + 1).min(SLEEP);
            if b.quiet >= SLEEP {
                b.spin = Vec3::ZERO;
                b.velocity = Vec3::ZERO;
            }
        }
        Ok(())
    }
}

fn root(islands: &mut [Island], mut i: usize) -> usize {
    while islands[i].parent != i {
        let parent = islands[i].parent;
        islands[i].parent = islands[parent].parent;
        i = islands[i].parent;
    }
    i
}

fn get_pair(slots: &mut [Option<Body>], [a, b]: [BodyKey; 2]) -> (&mut Body, &mut Body) {
    let [a, b] = slots.get_disjoint_mut([a.slot, b.slot]).unwrap();
    (a.as_mut().unwrap(), b.as_mut().unwrap())
}

fn relative(a: &Body, b: &Body, [r, s]: [Vec3; 2]) -> Vec3 {
    (a.velocity + a.spin.cross(r)) - (b.velocity + b.spin.cross(s))
}

fn apply(a: &mut Body, b: &mut Body, [r, s]: [Vec3; 2], impulse: Vec3) {
    a.velocity += impulse * a.inv_mass;
    b.velocity = b.velocity - impulse * b.inv_mass;
    a.spin += a.inertia(r.cross(impulse));
    b.spin = b.spin - b.inertia(s.cross(impulse));
}

fn effective_mass(a: &Body, b: &Body, [r, s]: [Vec3; 2], n: Vec3) -> f32 {
    let u = r.cross(n);
    let v = s.cross(n);
    1. / (a.inv_mass + b.inv_mass + u.dot(a.inertia(u)) + v.dot(b.inertia(v)))
}

fn advance(q: Rotation3, half_angle: Vec3) -> Result<Rotation3, PhysicsError> {
    let [x, y, z, w] = <[f32; 4]>::from(q);
    let v = Vec3::new(x, y, z);
    let next = v + half_angle * w + half_angle.cross(v);
    let scalar = w - half_angle.dot(v);
    Rotation3::from_unnormalized([next.x(), next.y(), next.z(), scalar])
        .map_err(|_| PhysicsError::NumericalFailure)
}

fn collide(
    pair: Pair,
    a: &Body,
    b: &Body,
    target: Primitive,
    dt: f32,
    old: Option<&Manifold>,
) -> Option<Manifold> {
    let mut shape = a.cuboid();
    let delta = (a.velocity - b.velocity) * dt;
    let impact = sat::cast(shape, delta, target, SKIN)?;
    let travel = delta * impact.time;
    shape.frame.center += travel;
    let n = impact.axis.normal;
    let patch = contacts::patch(
        shape,
        target,
        n,
        impact.axis.feature,
        SKIN * 10.,
        impact.axis.gap + travel.dot(n),
    );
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
        let mut target = if gap > 0. {
            -(gap - SKIN * 0.5).max(0.) / dt
        } else {
            ((-gap - SKIN * 0.5) * 0.15 / dt).clamp(0., 3.)
        };
        if speed < -0.7 && restitution > 0. {
            if gap <= SKIN {
                target = target.max(-speed * restitution);
            } else if speed < target {
                // A speculative constraint brakes to the impact point first.
                // Preserve the incident speed for the following contact.
                p.rebound = -speed * restitution;
            }
        }
        p.arms = arms;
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
                if gap <= SKIN && speed <= 0. && cache.points[i].rebound > 0. {
                    p.target = p.target.max(cache.points[i].rebound);
                }
                p.normal_impulse = cache.points[i].normal_impulse;
                let f = cache.points[i].friction_impulse;
                p.friction_impulse = f - n * f.dot(n);
            }
        }
    }
    // All points on a translation-only pair constrain the same degrees of
    // freedom. Keep just the tightest one, including on sloping triangles.
    let mut len = patch.count;
    if a.inv_inertia == Vec3::ZERO && b.inv_inertia == Vec3::ZERO {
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
    })
}

impl PhysicsWorld {
    /// Publish a whole fixed tick, or leave the last accepted state (including
    /// external impulses and its events) unchanged on failure.
    pub fn step(&mut self) -> Result<(), PhysicsError> {
        let w = &mut self.work;
        let cap = self.config.capacity;
        let dt = self.config.timestep / f32::from(SUBSTEPS);
        w.next.copy_from(&self.state);
        w.next.events.clear();
        w.next.tick = w.next.tick.checked_add(1).ok_or(PhysicsError::Exhausted)?;
        for b in w.next.slots.iter_mut().flatten() {
            if let Some(target) = b.target {
                b.velocity = (target - b.pose.translation) / self.config.timestep;
            }
        }
        for substep in 0..SUBSTEPS {
            for b in w
                .next
                .slots
                .iter_mut()
                .flatten()
                .filter(|b| b.dynamic() && b.quiet < SLEEP)
            {
                b.velocity += self.config.gravity * dt;
                if !finite(b.velocity) {
                    return Err(PhysicsError::NumericalFailure);
                }
            }
            w.collect(&self.meshes, dt, cap.pairs)?;
            w.narrow(&self.meshes, dt, cap.contacts, self.workers.as_ref())?;
            w.transitions();
            w.connect();
            w.solve(dt);
            w.integrate(dt)?;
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
        std::mem::swap(&mut w.next, &mut self.state);
        if self.dirty || self.state.tick.is_multiple_of(64) {
            self.synchronize();
        } else {
            self.tree.refit(|i| self.state.slots[i].unwrap().bounds());
        }
        Ok(())
    }
}
