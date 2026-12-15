//! Four independent islands with matching row connectivity. Each Vec4
//! holds one scalar from each island. Never reduce across lanes or change
//! the order of operations within a lane.
use super::{Body, Equation, ITERATIONS, Manifold, Projection, Vec3};
use glam::Vec4;
use std::array::from_fn;

// Keep both the working set and the worker stack bounded. Larger or
// mismatched islands use the same projection one at a time.
pub(in crate::backend::solver) const LIMIT: usize = 12;
type Vectors = [Vec4; 3];

fn gather(v: [Vec3; 4]) -> Vectors {
    from_fn(|i| Vec4::from_array(v.map(|x| x[i])))
}
fn dot(a: Vectors, b: Vectors) -> Vec4 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[derive(Default, Clone, Copy)]
struct Motion {
    velocity: Vectors,
    spin: Vec4,
    inv_mass: Vec4,
    inv_inertia: Vec4,
}
#[derive(Default, Clone, Copy)]
struct Patch {
    local: [usize; 2],
    normal: Vectors,
    tangent: Vectors,
    friction: Vec4,
    pairs: [Equation<Vec4>; 2],
    len: usize,
}

#[derive(Default)]
pub(in crate::backend::solver) struct Batch {
    bodies: [Motion; LIMIT],
    rows: [Patch; LIMIT],
}
impl Batch {
    pub(in crate::backend::solver) fn body(&mut self, i: usize, bodies: [&Body; 4], axis: usize) {
        self.bodies[i] = Motion {
            velocity: gather(bodies.map(|b| b.velocity)),
            spin: Vec4::from_array(bodies.map(|b| b.spin[axis])),
            inv_mass: Vec4::from_array(bodies.map(|b| b.inv_mass)),
            inv_inertia: Vec4::from_array(bodies.map(|b| b.inv_inertia[axis])),
        };
    }
    pub(in crate::backend::solver) fn row(
        &mut self,
        i: usize,
        local: [usize; 2],
        data: [&Manifold; 4],
        rows: [&Projection; 4],
    ) {
        let row = &mut self.rows[i];
        row.local = local;
        row.normal = gather(data.map(|m| m.normal));
        row.tangent = gather(rows.map(|p| p.tangent));
        row.friction = Vec4::from_array(data.map(|m| m.friction));
        row.len = data[0].len / 2;
        for (j, e) in row.pairs[..row.len].iter_mut().enumerate() {
            let points = rows.map(|p| &p.pairs[j]);
            *e = Equation {
                normal_arm: from_fn(|k| Vec4::from_array(points.map(|p| p.normal_arm[k]))),
                tangent_arm: from_fn(|k| Vec4::from_array(points.map(|p| p.tangent_arm[k]))),
                normal_mass: Vec4::from_array(points.map(|p| p.normal_mass)),
                tangent_mass: Vec4::from_array(points.map(|p| p.tangent_mass)),
                target: Vec4::from_array(points.map(|p| p.target)),
                tolerance: Vec4::from_array(points.map(|p| p.tolerance)),
                coupling: Vec4::from_array(points.map(|p| p.coupling)),
                normal: Vec4::from_array(points.map(|p| p.normal)),
                friction: Vec4::from_array(points.map(|p| p.friction)),
            };
        }
    }
    pub(in crate::backend::solver) fn solve(&mut self, count: usize) {
        let mut active = Vec4::ONE.cmpgt(Vec4::ZERO);
        for _ in 0..ITERATIONS {
            let mut changed = Vec4::ZERO.cmpgt(Vec4::ZERO);
            // Freeze converged lanes, including signed zeros in the
            // history. Other islands can continue independently.
            let all = active.all();
            let keep = |new, old| {
                if all {
                    new
                } else {
                    Vec4::select(active, new, old)
                }
            };
            for row in &mut self.rows[..count] {
                let [a, b] = self.bodies.get_disjoint_mut(row.local).unwrap();
                for p in &mut row.pairs[..row.len] {
                    let v = from_fn(|i| a.velocity[i] - b.velocity[i]);
                    let [n, f] = p.project(
                        [dot(v, row.normal), dot(v, row.tangent)],
                        [a.spin, b.spin],
                        row.friction,
                    );
                    let (x, y) = (n - p.normal, f - p.friction);
                    changed |= (x * x + y * y).cmpgt(p.tolerance);
                    for i in 0..3 {
                        let impulse = row.normal[i] * x + row.tangent[i] * y;
                        a.velocity[i] = keep(a.velocity[i] + impulse * a.inv_mass, a.velocity[i]);
                        b.velocity[i] = keep(b.velocity[i] - impulse * b.inv_mass, b.velocity[i]);
                    }
                    let torque = |i: usize| p.normal_arm[i] * x + p.tangent_arm[i] * y;
                    a.spin = keep(a.spin + torque(0) * a.inv_inertia, a.spin);
                    b.spin = keep(b.spin - torque(1) * b.inv_inertia, b.spin);
                    p.normal = keep(n, p.normal);
                    p.friction = keep(f, p.friction);
                }
            }
            active &= changed;
            if !active.any() {
                break;
            }
        }
    }
    pub(in crate::backend::solver) fn store_bodies(
        &self,
        lane: usize,
        bodies: &mut [Body],
        axis: usize,
    ) {
        for (b, v) in bodies.iter_mut().zip(&self.bodies) {
            b.velocity = v.velocity.map(|s| s[lane]).into();
            b.spin[axis] = v.spin[lane];
        }
    }
    pub(in crate::backend::solver) fn store_row(&self, lane: usize, i: usize, p: &mut Projection) {
        let row = &self.rows[i];
        for (out, e) in p.pairs[..row.len].iter_mut().zip(&row.pairs) {
            out.normal = e.normal[lane];
            out.friction = e.friction[lane];
        }
    }
}
