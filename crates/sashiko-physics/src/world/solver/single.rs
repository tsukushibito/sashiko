//! A dynamic body against one fixed or kinematic primitive. No other
//! constraint can write this body's velocity during this substep.
use super::{
    Body, ITERATIONS, Manifold, SLEEP, Vec3,
    impulse::{friction, iterate, masses, warm_start},
};

pub(super) fn solve(a: &mut Body, b: &Body, m: &mut Manifold) {
    if a.quiet >= SLEEP {
        return;
    }
    if a.spin == Vec3::ZERO
        && let Some(velocity) = support(a, b, m)
    {
        a.velocity = velocity;
        return;
    }
    let mut b = *b;
    if m.len >= 2 && super::planar::single(a, &mut b, m) {
        return;
    }
    let mass = masses(a, &b, m);
    warm_start(a, &mut b, m);
    for _ in 0..ITERATIONS {
        if !iterate(a, &mut b, m, &mass) {
            break;
        }
    }
}

// An isolated locked box has a single translational constraint. With
// no restitution the direct solve overwrites the entire impulse, so
// there is no need to search the old anchors. Recompute the same last
// corner, support plane and bias as the full contact path.
#[inline]
pub(super) fn solve_locked(a: &mut Body, b: &Body, m: &mut Manifold, dt: f32) -> bool {
    use crate::collision::{contacts, sat};
    use sashiko_math::Rotation3;
    if m.len != 1
        || a.inv_inertia != Vec3::ZERO
        || a.pose.rotation != Rotation3::IDENTITY
        || b.pose.rotation != Rotation3::IDENTITY
        || a.material.restitution != 0.
        || b.material.restitution != 0.
        || m.points[0].rebound != 0.
    {
        return false;
    }
    // A persistent layout contains boxes only and rules out platform motion.
    let (shape, target) = (a.cuboid(), b.cuboid());
    let Some(axis) = sat::aligned_axis(shape, target, super::SKIN) else {
        return false;
    };
    let sat::Feature::FaceB(i) = axis.feature else {
        return false;
    };
    let Some(face) = contacts::aligned_face(shape, target, axis.normal, i, super::PATCH_DEPTH)
    else {
        return false;
    };
    let w = face.points[3];
    m.normal = axis.normal;
    m.points[0].arms = [w.point - shape.frame.center, w.point - target.frame.center];
    m.points[0].gap = w.gap;
    m.points[0].target = super::separation_target(w.gap, dt);
    m.reusable = false;
    let t = translation(a, b, m);
    m.points[0].normal_impulse = t.normal;
    m.points[0].friction_impulse = t.tangent;
    a.velocity = t.velocity;
    true
}

#[derive(Clone, Copy)]
pub(super) struct Translation {
    pub velocity: Vec3,
    pub normal: f32,
    pub tangent: Vec3,
}

#[inline]
pub(super) fn translation(a: &Body, b: &Body, m: &Manifold) -> Translation {
    let n = m.normal;
    let mass = 1. / a.inv_mass;
    let target = m.points[0].target;
    let normal = ((target - (a.velocity - b.velocity).dot(n)) * mass).max(0.);
    let v = a.velocity + n * normal * a.inv_mass;
    let r = v - b.velocity;
    let f = friction((n * r.dot(n) - r) * mass, normal * m.friction);
    Translation {
        velocity: v + f * a.inv_mass,
        normal,
        tangent: f,
    }
}

// With no spin, every point has the same relative speed. Solve the
// translational normal constraint and project friction onto its Coulomb
// disk. A free box may use this solution only if the resulting impulse
// can pass through the centre of mass without leaving the support polygon.
fn support(a: &Body, b: &Body, m: &mut Manifold) -> Option<Vec3> {
    let Translation {
        velocity,
        normal,
        tangent: f,
    } = translation(a, b, m);
    let n = m.normal;
    let target = m.points[0].target;
    let weights = if a.inv_inertia == Vec3::ZERO {
        [1., 0., 0., 0.]
    } else {
        if m.len < 3 || normal <= 0. || n.dot(n) != 1. {
            return None;
        }
        let h = m.points[0].arms[0].dot(n);
        if m.points[1..m.len]
            .iter()
            .any(|p| p.target != target || p.arms[0].dot(n) != h)
        {
            return None;
        }
        let centre = (n + f / normal) * h;
        distribute(m, centre)?
    };
    for (p, w) in m.points[..m.len].iter_mut().zip(weights) {
        p.normal_impulse = normal * w;
        p.friction_impulse = f * w;
    }
    Some(velocity)
}

// Non-negative barycentric weights preserve both the total impulse and
// its moment. If the required pressure is outside the patch, the body
// may tip and must go through the full angular solver.
pub(super) fn distribute(m: &Manifold, centre: Vec3) -> Option<[f32; 4]> {
    let a = m.points[0].arms[0];
    let d = centre - a;
    for i in 1..m.len - 1 {
        let u = m.points[i].arms[0] - a;
        let v = m.points[i + 1].arms[0] - a;
        let area = u.cross(v).dot(m.normal);
        if !area.is_normal() {
            continue;
        }
        let x = d.cross(v).dot(m.normal) / area;
        let y = u.cross(d).dot(m.normal) / area;
        let z = 1. - (x + y);
        if x >= 0. && y >= 0. && z >= 0. {
            let mut w = [z, 0., 0., 0.];
            w[i] = x;
            w[i + 1] = y;
            return Some(w);
        }
    }
    None
}
