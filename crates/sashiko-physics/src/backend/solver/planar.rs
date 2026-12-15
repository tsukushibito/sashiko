//! A pair of reflected contact points can share an impulse if the
//! relative motion has no component through the symmetry plane. Equal
//! halves preserve the total force, cancel the two out-of-plane moments
//! and satisfy both Coulomb disks. Without this symmetry use the 3D rows.
use super::{
    Body, ITERATIONS, Manifold, Vec3,
    impulse::{Lane, VELOCITY_TOLERANCE},
};
use crate::backend::geometry::AXES;

pub(super) fn invariant(body: &Body, axis: usize) -> bool {
    if body.velocity[axis] != 0. || body.spin != AXES[axis] * body.spin[axis] {
        return false;
    }
    let q = <[f32; 4]>::from(body.pose.rotation);
    // The rotation axis must remain a principal axis of the inertia.
    body.inv_inertia == Vec3::ZERO || (q[(axis + 1) % 3] == 0. && q[(axis + 2) % 3] == 0.)
}

#[derive(Clone, Copy, Default)]
struct Equation<T> {
    // Angular moment arms for the normal and in-plane tangent.
    normal_arm: [T; 2],
    tangent_arm: [T; 2],
    normal_mass: T,
    tangent_mass: T,
    coupling: T,
    tolerance: T,
    target: T,
    normal: T,
    friction: T,
}

impl<T: Lane> Equation<T> {
    #[inline]
    fn project(&self, [vn, vt]: [T; 2], [a, b]: [T; 2], coefficient: T) -> [T; 2] {
        let [rn, sn] = self.normal_arm;
        let [rt, st] = self.tangent_arm;
        let speed = vn + rn * a - sn * b;
        let normal = (self.normal + (self.target - speed) * self.normal_mass).lower(T::ZERO);
        // Account for the normal update before projecting friction.
        let slip = vt + rt * a - st * b + self.coupling * (normal - self.normal);
        let limit = coefficient * normal;
        let friction = (self.friction - slip * self.tangent_mass)
            .upper(limit)
            .lower(-limit);
        [normal, friction]
    }
}

mod lanes;
pub(super) use lanes::{Batch, LIMIT};

#[derive(Clone, Copy)]
pub(super) struct Projection {
    tangent: Vec3,
    pairs: [Equation<f32>; 2],
    indices: [[usize; 2]; 2],
}

impl Projection {
    pub(super) fn new(a: &Body, b: &Body, m: &Manifold, k: usize) -> Option<Self> {
        if m.normal[k] != 0. || !matches!(m.len, 2 | 4) {
            return None;
        }
        let tangent = AXES[k].cross(m.normal);
        let mirror = |x: Vec3, y: Vec3| {
            let mut v = x;
            v[k] = -v[k];
            v == y
        };
        let pair = |i: usize, j: usize| {
            let (p, q) = (&m.points[i], &m.points[j]);
            let [r, s] = p.arms;
            if p.target != q.target
                || p.rebound != q.rebound
                || !mirror(r, q.arms[0])
                || (b.dynamic() && !mirror(s, q.arms[1]))
            {
                return None;
            }
            let rn = r.cross(m.normal)[k];
            let rt = r.cross(tangent)[k];
            let sn = s.cross(m.normal)[k];
            let st = s.cross(tangent)[k];
            let (ia, ib) = (a.inv_inertia[k], b.inv_inertia[k]);
            let mass = a.inv_mass + b.inv_mass;
            let bound = mass + ia * (rn * rn + rt * rt) + ib * (sn * sn + st * st);
            Some((
                [i, j],
                Equation {
                    normal_arm: [rn, sn],
                    tangent_arm: [rt, st],
                    normal_mass: 1. / (mass + ia * rn * rn + ib * sn * sn),
                    tangent_mass: 1. / (mass + ia * rt * rt + ib * st * st),
                    coupling: ia * rn * rt + ib * sn * st,
                    tolerance: (VELOCITY_TOLERANCE / bound).powi(2),
                    target: p.target,
                    normal: p.normal_impulse + q.normal_impulse,
                    friction: (p.friction_impulse + q.friction_impulse).dot(tangent),
                },
            ))
        };
        let (ids, first) = (1..m.len).find_map(|j| pair(0, j))?;
        let mut pairs = [first; 2];
        let mut indices = [ids; 2];
        if m.len == 4 {
            let (i, j) = match ids[1] {
                1 => (2, 3),
                2 => (1, 3),
                _ => (1, 2),
            };
            (indices[1], pairs[1]) = pair(i, j)?;
        }
        Some(Self {
            pairs,
            tangent,
            indices,
        })
    }

    pub(super) fn warm_start(&self, a: &mut Body, b: &mut Body, m: &Manifold, k: usize) {
        for p in &self.pairs[..m.len / 2] {
            p.apply(a, b, m.normal, self.tangent, k, [p.normal, p.friction]);
        }
    }

    pub(super) fn iterate(&mut self, a: &mut Body, b: &mut Body, m: &Manifold, k: usize) -> bool {
        let mut changed = false;
        let n = m.normal;
        let t = self.tangent;
        for p in &mut self.pairs[..m.len / 2] {
            let relative = a.velocity - b.velocity;
            let [normal, friction] = p.project(
                [relative.dot(n), relative.dot(t)],
                [a.spin[k], b.spin[k]],
                m.friction,
            );
            let x = normal - p.normal;
            let y = friction - p.friction;
            changed |= x * x + y * y > p.tolerance;
            p.apply(a, b, n, t, k, [x, y]);
            p.normal = normal;
            p.friction = friction;
        }
        changed
    }

    pub(super) fn publish(&self, m: &mut Manifold) {
        for (p, pair) in self.pairs[..m.len / 2].iter().zip(self.indices) {
            for i in pair {
                m.points[i].normal_impulse = p.normal * 0.5;
                m.points[i].friction_impulse = self.tangent * (p.friction * 0.5);
            }
        }
    }
}

impl Equation<f32> {
    #[inline]
    fn apply(&self, a: &mut Body, b: &mut Body, n: Vec3, t: Vec3, k: usize, [x, y]: [f32; 2]) {
        let impulse = n * x + t * y;
        a.velocity += impulse * a.inv_mass;
        a.spin[k] += (self.normal_arm[0] * x + self.tangent_arm[0] * y) * a.inv_inertia[k];
        b.velocity = b.velocity - impulse * b.inv_mass;
        b.spin[k] -= (self.normal_arm[1] * x + self.tangent_arm[1] * y) * b.inv_inertia[k];
    }
}

pub(super) fn single(a: &mut Body, b: &mut Body, m: &mut Manifold) -> bool {
    for k in 0..3 {
        if m.normal[k] == 0.
            && invariant(a, k)
            && invariant(b, k)
            && let Some(mut row) = Projection::new(a, b, m, k)
        {
            row.warm_start(a, b, m, k);
            for _ in 0..ITERATIONS {
                if !row.iterate(a, b, m, k) {
                    break;
                }
            }
            row.publish(m);
            return true;
        }
    }
    false
}
