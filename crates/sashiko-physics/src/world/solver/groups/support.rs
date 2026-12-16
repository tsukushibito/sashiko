//! Reduced contact systems. Test the complete island before changing any
//! velocity or cached impulse. The ordinary solver can always take over.
use super::{Prepared, Work};
use crate::{
    collision::AXES,
    world::solver::{ITERATIONS, planar, single},
};
use sashiko_math::Vec3;

impl Work<'_> {
    // When many boxes touch the same support, applying its reaction
    // can satisfy every side contact without transferring any impulse
    // between the boxes. Try multiply connected groups only: there is
    // then a scratch slot for every body, including fixed endpoints.
    pub(super) fn balanced(&mut self) -> bool {
        if self.prepared.len() < self.bodies.len()
            || self.bodies.iter().any(|b| b.inv_inertia != Vec3::ZERO)
        {
            return false;
        }
        let trial = &mut self.prepared[..self.bodies.len()];
        trial.fill(Prepared::Empty);
        for row in &*self.contacts {
            let [i, j] = row.local;
            let (a, b) = (&self.bodies[i], &self.bodies[j]);
            if !b.dynamic() {
                if !matches!(trial[i], Prepared::Empty) {
                    return false;
                }
                trial[i] = Prepared::Support(single::translation(a, b, &row.data));
            }
        }
        for row in &*self.contacts {
            let [i, j] = row.local;
            if self.bodies[j].dynamic() {
                let (Prepared::Support(a), Prepared::Support(b)) = (&trial[i], &trial[j]) else {
                    return false;
                };
                if (a.velocity - b.velocity).dot(row.data.normal) < row.data.points[0].target {
                    return false;
                }
            }
        }
        for row in &mut *self.contacts {
            let [i, j] = row.local;
            let p = &mut row.data.points[0];
            if self.bodies[j].dynamic() {
                p.normal_impulse = 0.;
                p.friction_impulse = Vec3::ZERO;
            } else {
                let Prepared::Support(t) = &trial[i] else {
                    unreachable!()
                };
                self.bodies[i].velocity = t.velocity;
                p.normal_impulse = t.normal;
                p.friction_impulse = t.tangent;
            }
        }
        true
    }

    // For motion along one common normal, a reaction through both
    // centres gives zero torque. Solve that one degree of freedom per
    // body and distribute each impulse over its actual support polygon.
    pub(super) fn centered(&mut self) -> bool {
        let n = self.contacts[0].data.normal;
        let Some(k) = AXES.iter().position(|&axis| n == axis || n == -axis) else {
            return false;
        };
        if self
            .bodies
            .iter()
            .any(|b| b.spin != Vec3::ZERO || b.velocity.cross(n) != Vec3::ZERO)
        {
            return false;
        }
        for (row, slot) in self.contacts.iter().zip(&mut *self.prepared) {
            let m = &row.data;
            let [i, j] = row.local;
            let (a, b) = (&self.bodies[i], &self.bodies[j]);
            if m.len < 3
                || (m.normal != n && m.normal != -n)
                || (b.dynamic() && (a.pose.translation - b.pose.translation).cross(n) != Vec3::ZERO)
            {
                return false;
            }
            let first = &m.points[0];
            if m.points[1..m.len]
                .iter()
                .any(|p| p.target != first.target || p.arms[0][k] != first.arms[0][k])
            {
                return false;
            }
            let centre = m.normal * first.arms[0].dot(m.normal);
            let Some(weights) = single::distribute(m, centre) else {
                return false;
            };
            *slot = Prepared::Weights(weights);
        }
        for row in &mut *self.contacts {
            let m = &mut row.data;
            let [a, b] = self.bodies.get_disjoint_mut(row.local).unwrap();
            let total = m.points[..m.len]
                .iter()
                .map(|p| p.normal_impulse)
                .sum::<f32>();
            m.points[0].normal_impulse = total;
            let d = total * m.normal[k];
            a.velocity[k] += d * a.inv_mass;
            b.velocity[k] -= d * b.inv_mass;
        }
        for _ in 0..ITERATIONS {
            let mut changed = false;
            for row in &mut *self.contacts {
                let m = &mut row.data;
                let p = &mut m.points[0];
                let [a, b] = self.bodies.get_disjoint_mut(row.local).unwrap();
                let normal = m.normal[k];
                let speed = (a.velocity[k] - b.velocity[k]) * normal;
                let total =
                    (p.normal_impulse + (p.target - speed) / (a.inv_mass + b.inv_mass)).max(0.);
                let d = normal * (total - p.normal_impulse);
                a.velocity[k] += d * a.inv_mass;
                b.velocity[k] -= d * b.inv_mass;
                p.normal_impulse = total;
                changed |= d != 0.;
            }
            if !changed {
                break;
            }
        }
        for (row, slot) in self.contacts.iter_mut().zip(&*self.prepared) {
            let m = &mut row.data;
            let total = m.points[0].normal_impulse;
            let Prepared::Weights(weights) = slot else {
                unreachable!()
            };
            for (p, w) in m.points[..m.len].iter_mut().zip(weights) {
                p.normal_impulse = total * w;
                p.friction_impulse = Vec3::ZERO;
            }
        }
        true
    }

    pub(super) fn planar(&mut self) -> bool {
        let first = &self.contacts[0].data;
        if first.len < 2 {
            return false;
        }
        let normal = first.normal;
        (0..3).any(|k| normal[k] == 0. && self.reflected(k))
    }

    fn reflected(&mut self, k: usize) -> bool {
        if !self.project(k) {
            return false;
        }
        self.warm_planar(k);
        self.iterate_planar(k);
        true
    }

    fn project(&mut self, k: usize) -> bool {
        if self.bodies.iter().any(|b| !planar::invariant(b, k)) {
            return false;
        }
        for (row, slot) in self.contacts.iter().zip(&mut *self.prepared) {
            let [i, j] = row.local;
            let Some(p) = planar::Projection::new(&self.bodies[i], &self.bodies[j], &row.data, k)
            else {
                return false;
            };
            *slot = Prepared::Planar(p);
        }
        true
    }

    fn warm_planar(&mut self, k: usize) {
        for (row, slot) in self.contacts.iter().zip(&*self.prepared) {
            let [a, b] = self.bodies.get_disjoint_mut(row.local).unwrap();
            let Prepared::Planar(p) = slot else {
                unreachable!()
            };
            p.warm_start(a, b, &row.data, k);
        }
    }

    fn iterate_planar(&mut self, k: usize) {
        for _ in 0..ITERATIONS {
            let mut changed = false;
            for (row, slot) in self.contacts.iter().zip(&mut *self.prepared) {
                let [a, b] = self.bodies.get_disjoint_mut(row.local).unwrap();
                let Prepared::Planar(p) = slot else {
                    unreachable!()
                };
                changed |= p.iterate(a, b, &row.data, k);
            }
            if !changed {
                break;
            }
        }
        for (row, slot) in self.contacts.iter_mut().zip(&*self.prepared) {
            let Prepared::Planar(p) = slot else {
                unreachable!()
            };
            p.publish(&mut row.data);
        }
    }

    pub(super) fn batch(&mut self, size: &super::Size) -> bool {
        let (nb, nc) = (size.bodies, size.contacts);
        // A nonzero spin on a rotating body rules out centered motion
        // and the translation-only support solve.
        if !self.bodies.chunks_exact(nb).all(|bodies| {
            bodies
                .iter()
                .any(|b| b.spin != Vec3::ZERO && b.inv_inertia != Vec3::ZERO)
        }) {
            return false;
        }
        for lane in 1..4 {
            if !(0..nc).all(|i| {
                let a = &self.contacts[i];
                let b = &self.contacts[lane * nc + i];
                a.local == b.local && a.data.len == b.data.len
            }) {
                return false;
            }
        }
        let axis = (0..3)
            .find(|&k| self.bodies[..nb].iter().any(|b| b.spin[k] != 0.))
            .unwrap();
        // Do not warm-start before all four lanes agree on the solve.
        // With non-planar spins an isotropic 3D batch can still work.
        for lane in 0..4 {
            if !self.one(lane, size).project(axis) {
                return self.spatial(size);
            }
        }
        for lane in 0..4 {
            self.one(lane, size).warm_planar(axis);
        }
        let mut batch = planar::Batch::default();
        for i in 0..nb {
            batch.body(i, std::array::from_fn(|k| &self.bodies[k * nb + i]), axis);
        }
        for i in 0..nc {
            let data = std::array::from_fn(|k| &self.contacts[k * nc + i].data);
            let projections = std::array::from_fn(|k| {
                let Prepared::Planar(p) = &self.prepared[k * nc + i] else {
                    unreachable!()
                };
                p
            });
            batch.row(i, self.contacts[i].local, data, projections);
        }
        batch.solve(nc);
        for lane in 0..4 {
            let w = self.one(lane, size);
            batch.store_bodies(lane, w.bodies, axis);
            for (i, (row, slot)) in w.contacts.iter_mut().zip(w.prepared).enumerate() {
                let Prepared::Planar(p) = slot else {
                    unreachable!()
                };
                batch.store_row(lane, i, p);
                p.publish(&mut row.data);
            }
        }
        true
    }
}
