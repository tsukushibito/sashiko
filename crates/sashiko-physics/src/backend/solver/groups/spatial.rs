//! Four independent 3D contacts per vector. Match the scalar order
//! inside each lane, including the warm start and per-island convergence.
use super::super::{
    impulse::{Response, Vector},
    packed::Vectors,
    planar::LIMIT,
};
use super::{ITERATIONS, Prepared, Size, Vec3, Work, masses, warm_start};
use glam::Vec4;
use std::array::from_fn;

#[derive(Clone, Copy, Default)]
struct Motion {
    velocity: Vectors,
    spin: Vectors,
    inv_mass: Vec4,
    inv_inertia: Vec4,
}
#[derive(Clone, Copy, Default)]
struct Point {
    arms: [Vectors; 2],
    target: Vec4,
    mass: Response<Vectors, Vec4>,
    normal: Vec4,
    friction: Vectors,
}
#[derive(Clone, Copy, Default)]
struct Patch {
    local: [usize; 2],
    normal: Vectors,
    friction: Vec4,
    points: [Point; 4],
    len: usize,
    moving: bool,
}

fn solve(bodies: &mut [Motion], rows: &mut [Patch]) {
    let mut active = Vec4::ONE.cmpgt(Vec4::ZERO);
    for _ in 0..ITERATIONS {
        let mut changed = Vec4::ZERO.cmpgt(Vec4::ZERO);
        let all = active.all();
        let select = |new, old| {
            if all {
                new
            } else {
                Vec4::select(active, new, old)
            }
        };
        let keep = |new: Vectors, old: Vectors| Vectors(from_fn(|i| select(new.0[i], old.0[i])));
        for row in &mut *rows {
            let [a, b] = bodies.get_disjoint_mut(row.local).unwrap();
            for p in &mut row.points[..row.len] {
                let [r, s] = p.arms;
                let base = if row.moving {
                    b.velocity + b.spin.cross(s)
                } else {
                    b.velocity
                };
                let v = (a.velocity + a.spin.cross(r)) - base;
                let (normal, friction, impulse) =
                    p.mass
                        .project(v, row.normal, row.friction, p.target, p.normal, p.friction);
                changed |= impulse.dot(impulse).cmpgt(p.mass.tolerance);
                a.velocity = keep(a.velocity + impulse * a.inv_mass, a.velocity);
                a.spin = keep(a.spin + r.cross(impulse) * a.inv_inertia, a.spin);
                if row.moving {
                    b.velocity = keep(b.velocity - impulse * b.inv_mass, b.velocity);
                    b.spin = keep(b.spin - s.cross(impulse) * b.inv_inertia, b.spin);
                }
                p.normal = select(normal, p.normal);
                p.friction = keep(friction, p.friction);
            }
        }
        active &= changed;
        if !active.any() {
            break;
        }
    }
}

impl Work<'_> {
    pub(super) fn spatial(&mut self, size: &Size) -> bool {
        let (nb, nc) = (size.bodies, size.contacts);
        // Every island needs the full angular solver. A spin about two
        // coordinate axes excludes the planar and centered paths.
        if !self.bodies.chunks_exact(nb).all(|bodies| {
            bodies
                .iter()
                .any(|b| b.spin.to_array().into_iter().filter(|&s| s != 0.).count() >= 2)
        }) {
            return false;
        }
        // The angular update is componentwise only for isotropic
        // inertia. Check every lane before touching any velocities.
        if self.bodies.iter().any(|b| {
            b.dynamic()
                && (b.inv_inertia.x() == 0. || b.inv_inertia != Vec3::ONE * b.inv_inertia.x())
        }) {
            return false;
        }
        for lane in 1..4 {
            if !(0..nb).all(|i| self.bodies[i].dynamic() == self.bodies[lane * nb + i].dynamic()) {
                return false;
            }
        }
        for lane in 0..4 {
            let w = self.one(lane, size);
            for (row, slot) in w.contacts.iter().zip(w.prepared) {
                let [a, b] = w.bodies.get_disjoint_mut(row.local).unwrap();
                *slot = Prepared::Spatial(masses(a, b, &row.data));
                warm_start(a, b, &row.data);
            }
        }
        // Most small components need only a fraction of the maximum
        // scratch. Keep the hot array initializations local to that size.
        if nc <= 4 && nb <= 5 {
            self.packed::<4, 5>(size)
        } else {
            self.packed::<LIMIT, LIMIT>(size)
        }
    }
    fn packed<const ROWS: usize, const BODIES: usize>(&mut self, size: &Size) -> bool {
        let (nb, nc) = (size.bodies, size.contacts);
        let mut bodies = [Motion::default(); BODIES];
        for (i, body) in bodies[..nb].iter_mut().enumerate() {
            let b = [0, 1, 2, 3].map(|k| &self.bodies[k * nb + i]);
            *body = Motion {
                velocity: Vectors::gather(b.map(|b| b.velocity)),
                spin: Vectors::gather(b.map(|b| b.spin)),
                inv_mass: Vec4::from_array(b.map(|b| b.inv_mass)),
                inv_inertia: Vec4::from_array(b.map(|b| b.inv_inertia.x())),
            };
        }
        let mut rows = [Patch::default(); ROWS];
        for (i, row) in rows[..nc].iter_mut().enumerate() {
            let data = [0, 1, 2, 3].map(|k| &self.contacts[k * nc + i].data);
            let masses = [0, 1, 2, 3].map(|k| {
                let Prepared::Spatial(m) = &self.prepared[k * nc + i] else {
                    unreachable!()
                };
                m
            });
            row.local = self.contacts[i].local;
            row.normal = Vectors::gather(data.map(|m| m.normal));
            row.friction = Vec4::from_array(data.map(|m| m.friction));
            row.len = data[0].len;
            row.moving = self.bodies[row.local[1]].dynamic();
            for (j, p) in row.points[..row.len].iter_mut().enumerate() {
                let pts = data.map(|m| &m.points[j]);
                let mass = masses.map(|m| &m[j]);
                *p = Point {
                    arms: from_fn(|k| Vectors::gather(pts.map(|p| p.arms[k]))),
                    target: Vec4::from_array(pts.map(|p| p.target)),
                    mass: Response {
                        normal_delta: Vectors::gather(mass.map(|m| m.normal_delta)),
                        normal: Vec4::from_array(mass.map(|m| m.normal)),
                        tangent: Vec4::from_array(mass.map(|m| m.tangent)),
                        tolerance: Vec4::from_array(mass.map(|m| m.tolerance)),
                    },
                    normal: Vec4::from_array(pts.map(|p| p.normal_impulse)),
                    friction: Vectors::gather(pts.map(|p| p.friction_impulse)),
                };
            }
        }
        solve(&mut bodies[..nb], &mut rows[..nc]);
        for k in 0..4 {
            let w = self.one(k, size);
            for (b, result) in w.bodies.iter_mut().zip(&bodies) {
                b.velocity = result.velocity.get(k);
                b.spin = result.spin.get(k);
            }
            for (c, row) in w.contacts.iter_mut().zip(&rows) {
                for (p, out) in c.data.points[..row.len].iter_mut().zip(&row.points) {
                    p.normal_impulse = out.normal[k];
                    p.friction_impulse = out.friction.get(k);
                }
            }
        }
        true
    }
}
