//! A packet holds four patches of the same length and endpoint kind.
//! The coloring keeps their writable body indices disjoint. A short
//! packet repeats its first lane. Only real lanes are published.
use super::super::{
    Body, Manifold, SKIN, Vec3,
    impulse::{Lane, Response, Vector},
    packed::Vectors,
};
use super::Slot;
use crate::backend::geometry::{AXES, Frame};
use glam::Vec4;
use std::array::from_fn;

#[derive(Default)]
struct Motion {
    velocity: Vectors,
    spin: Vectors,
}

impl Motion {
    #[inline(always)]
    fn gather(slots: [&Slot; 4]) -> Self {
        let motion = slots.map(Slot::get);
        Self {
            velocity: Vectors::gather(motion.map(|[v, _]| v)),
            spin: Vectors::gather(motion.map(|[_, w]| w)),
        }
    }

    #[inline(always)]
    fn store(&self, slots: [&Slot; 4]) {
        for (i, slot) in slots.iter().enumerate() {
            slot.set(self.velocity.get(i), self.spin.get(i));
        }
    }
}

#[derive(Default)]
struct Inverse {
    mass: Vec4,
    largest: Vec4,
    columns: [Vectors; 3],
}

impl Inverse {
    #[inline(always)]
    fn angular<const UNIFORM: bool>(&self, v: Vectors) -> Vectors {
        if UNIFORM {
            return v * self.largest;
        }
        let [x, y, z] = self.columns;
        x * v.0[0] + y * v.0[1] + z * v.0[2]
    }
}

#[derive(Default)]
struct Anchor {
    arms: [Vectors; 2],
    response: Response<Vectors, Vec4>,
    normal: Vec4,
    friction: Vectors,
    gap: Vec4,
    target: Vec4,
}

#[derive(Default)]
pub(super) struct Packet {
    pub(super) source: [usize; 4],
    ids: [[usize; 4]; 2],
    inverse: [Inverse; 2],
    uniform: bool,
    moving: bool,
    normal: Vectors,
    friction: Vec4,
    points: [Anchor; 4],
    len: usize,
}

// Four copies of separation_target with the same branch at zero.
fn bias(gap: Vec4, dt: f32) -> Vec4 {
    let half = Vec4::splat(SKIN * 0.5);
    let recovery = ((-gap - half) * 0.15 / dt)
        .lower(Vec4::ZERO)
        .upper(Vec4::splat(3.));
    let closing = -(gap - half).lower(Vec4::ZERO) / dt;
    Vec4::select(gap.cmpgt(Vec4::ZERO), closing, recovery)
}

impl Packet {
    pub(super) fn prepare(
        &mut self,
        contacts: &[Manifold],
        slots: &[Option<Body>],
        state: &[Slot],
        dt: f32,
    ) {
        let ms = self.source.map(|i| &contacts[i]);
        self.uniform = true;
        for (k, inv) in self.inverse.iter_mut().enumerate() {
            self.ids[k] = ms.map(|m| m.pair[k].slot);
            let bodies = self.ids[k].map(|i| slots[i].as_ref().unwrap());
            inv.mass = Vec4::from_array(bodies.map(|b| b.inv_mass));
            inv.largest = Vec4::from_array(bodies.map(|b| {
                let v = b.inv_inertia;
                v.x().max(v.y()).max(v.z())
            }));
            self.uniform &= bodies
                .iter()
                .all(|b| b.inv_inertia == Vec3::ONE * b.inv_inertia.x());
        }
        // Apply the world inverse inertia to the basis once. Cubes
        // only need the common eigenvalue. A fixed end has zero inertia.
        if !self.uniform {
            for (inv, ids) in self.inverse.iter_mut().zip(self.ids) {
                let rows = ids.map(|i| {
                    let b = slots[i].as_ref().unwrap();
                    if b.inv_inertia == Vec3::ONE * b.inv_inertia.x() {
                        return AXES.map(|axis| axis * b.inv_inertia.x());
                    }
                    let frame = Frame::new(b.pose);
                    AXES.map(|axis| b.anisotropic_inertia(frame, axis))
                });
                inv.columns = from_fn(|k| Vectors::gather(rows.map(|r| r[k])));
            }
        }
        self.len = ms[0].len;
        self.moving = self.inverse[1].mass[0] > 0.;
        self.normal = Vectors::gather(ms.map(|m| m.normal));
        self.friction = Vec4::from_array(ms.map(|m| m.friction));
        for (j, point) in self.points[..self.len].iter_mut().enumerate() {
            let pts = ms.map(|m| &m.points[j]);
            point.arms = from_fn(|k| Vectors::gather(pts.map(|q| q.arms[k])));
            point.normal = Vec4::from_array(pts.map(|q| q.normal_impulse));
            point.friction = Vectors::gather(pts.map(|q| q.friction_impulse));
            point.gap = Vec4::from_array(pts.map(|q| q.gap));
        }
        if self.uniform {
            self.warm::<true, true>(slots, state, dt)
        } else {
            self.warm::<true, false>(slots, state, dt)
        }
    }

    pub(super) fn refresh(&mut self, slots: &[Option<Body>], state: &[Slot], dt: f32) {
        if self.uniform {
            self.warm::<false, true>(slots, state, dt)
        } else {
            self.warm::<false, false>(slots, state, dt)
        }
    }

    // Transport the contact along its normal by the first substep's
    // relative point velocity. Read the *completed* velocities from the
    // body slots, independently of the ongoing second warm start.
    fn warm<const FIRST: bool, const UNIFORM: bool>(
        &mut self,
        slots: &[Option<Body>],
        state: &[Slot],
        dt: f32,
    ) {
        let [a, b] = self.ids.map(|ids| ids.map(|i| &state[i]));
        let (mut x, mut y) = (Motion::gather(a), Motion::gather(b));
        let [ia, ib] = &self.inverse;
        let [first, second] = self.ids.map(|ids| {
            if FIRST {
                return Motion::default();
            }
            let bs = ids.map(|i| slots[i].as_ref().unwrap());
            Motion {
                velocity: Vectors::gather(bs.map(|b| b.velocity)),
                spin: Vectors::gather(bs.map(|b| b.spin)),
            }
        });
        let n = self.normal;
        for point in &mut self.points[..self.len] {
            let [r, s] = point.arms;
            if FIRST {
                let mass = ia.mass + ib.mass;
                let response = n * mass
                    + ia.angular::<UNIFORM>(r.cross(n)).cross(r)
                    + ib.angular::<UNIFORM>(s.cross(n)).cross(s);
                let tangent = Vec4::ONE / (mass + ia.largest * r.dot(r) + ib.largest * s.dot(s));
                point.response = Response {
                    normal_delta: response,
                    normal: Vec4::ONE / response.dot(n),
                    tangent,
                    ..Default::default()
                };
            } else {
                let v = (first.velocity + first.spin.cross(r))
                    - (second.velocity + second.spin.cross(s));
                point.gap += v.dot(n) * dt;
            }
            point.target = bias(point.gap, dt);
            let impulse = n * point.normal + point.friction;
            x.velocity = x.velocity + impulse * ia.mass;
            x.spin = x.spin + ia.angular::<UNIFORM>(r.cross(impulse));
            if self.moving {
                y.velocity = y.velocity - impulse * ib.mass;
                y.spin = y.spin - ib.angular::<UNIFORM>(s.cross(impulse));
            }
        }
        x.store(a);
        if self.moving {
            y.store(b);
        }
    }

    pub(super) fn solve(&mut self, state: &[Slot]) {
        match (self.moving, self.uniform) {
            (true, true) => self.iterate::<true, true>(state),
            (true, false) => self.iterate::<true, false>(state),
            (false, true) => self.iterate::<false, true>(state),
            (false, false) => self.iterate::<false, false>(state),
        }
    }
    #[inline(always)]
    fn iterate<const DYNAMIC: bool, const UNIFORM: bool>(&mut self, state: &[Slot]) {
        let [a, b] = self.ids.map(|ids| ids.map(|i| &state[i]));
        let mut x = Motion::gather(a);
        // Prescribed motion is excluded before constructing the graph.
        let mut y = if DYNAMIC {
            Motion::gather(b)
        } else {
            Motion::default()
        };
        let [ia, ib] = &self.inverse;
        for point in &mut self.points[..self.len] {
            let [r, s] = point.arms;
            let base = if DYNAMIC {
                y.velocity + y.spin.cross(s)
            } else {
                y.velocity
            };
            let v = x.velocity + x.spin.cross(r) - base;
            let (normal, tangent, impulse) = point.response.project(
                v,
                self.normal,
                self.friction,
                point.target,
                point.normal,
                point.friction,
            );
            x.velocity = x.velocity + impulse * ia.mass;
            x.spin = x.spin + ia.angular::<UNIFORM>(r.cross(impulse));
            if DYNAMIC {
                y.velocity = y.velocity - impulse * ib.mass;
                y.spin = y.spin - ib.angular::<UNIFORM>(s.cross(impulse));
            }
            point.normal = normal;
            point.friction = tangent;
        }
        x.store(a);
        if DYNAMIC {
            y.store(b);
        }
    }

    pub(super) fn publish_lane(&self, m: &mut Manifold, k: usize) {
        for (point, out) in m.points[..m.len].iter_mut().zip(&self.points) {
            point.normal_impulse = out.normal[k];
            point.friction_impulse = out.friction.get(k);
        }
    }
}
