//! Constraint rows for the sequential impulse solver. The projected
//! impulse is part of the next substep's warm start. Effective masses
//! depend only on geometry and mass and are local to this solve.
use super::{Body, Manifold, Vec3};
use glam::Vec4;

// Keep the scalar solver and the four independent lanes in exactly
// the same arithmetic order, including the sign chosen at a zero bound.
pub(super) trait Lane:
    Copy
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::Mul<Output = Self>
    + std::ops::Neg<Output = Self>
{
    const ZERO: Self;
    fn upper(self, rhs: Self) -> Self;
    fn lower(self, rhs: Self) -> Self;
}
impl Lane for f32 {
    const ZERO: Self = 0.;
    fn upper(self, rhs: Self) -> Self {
        if self < rhs { self } else { rhs }
    }
    fn lower(self, rhs: Self) -> Self {
        if self > rhs { self } else { rhs }
    }
}

impl Lane for Vec4 {
    const ZERO: Self = Vec4::ZERO;
    fn upper(self, rhs: Self) -> Self {
        Self::select(self.cmplt(rhs), self, rhs)
    }
    fn lower(self, rhs: Self) -> Self {
        Self::select(self.cmpgt(rhs), self, rhs)
    }
}

// Keep the impulse law independent of whether one or four islands are
// evaluated. All reductions over XYZ run in the same scalar order.
pub(super) trait Vector:
    Copy
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::Mul<Self::Scalar, Output = Self>
{
    type Scalar: Lane;
    fn dot(self, other: Self) -> Self::Scalar;
    fn project_friction(self, bound: Self::Scalar) -> Self;
}

impl Vector for Vec3 {
    type Scalar = f32;
    fn dot(self, other: Self) -> f32 {
        Vec3::dot(self, other)
    }
    fn project_friction(self, bound: f32) -> Self {
        friction(self, bound)
    }
}

impl<V: Vector> Response<V, V::Scalar> {
    #[inline(always)]
    pub(super) fn project(
        &self,
        v: V,
        n: V,
        coefficient: V::Scalar,
        target: V::Scalar,
        old_normal: V::Scalar,
        old_friction: V,
    ) -> (V::Scalar, V, V) {
        // Relative velocity is affine in the impulse. Predict the normal
        // correction locally, then apply both components in one update.
        let normal = (old_normal + (target - v.dot(n)) * self.normal).lower(V::Scalar::ZERO);
        let delta = normal - old_normal;
        let after = v + self.normal_delta * delta;
        let tangent = after - n * after.dot(n);
        let f = (old_friction - tangent * self.tangent).project_friction(normal * coefficient);
        let impulse = n * delta + (f - old_friction);
        (normal, f, impulse)
    }
}

// A point correction below 5% of the 0.01 m/s linear sleep threshold
// need not force another iteration. Substeps and the iteration cap do
// not depend on the number of participants or on wall time.
pub(super) const VELOCITY_TOLERANCE: f32 = 0.0005;

pub(super) fn warm_start(a: &mut Body, b: &mut Body, m: &Manifold) {
    for p in &m.points[..m.len] {
        apply(
            a,
            b,
            p.arms,
            m.normal * p.normal_impulse + p.friction_impulse,
        );
    }
}

pub(super) fn iterate(a: &mut Body, b: &mut Body, m: &mut Manifold, mass: &Mass) -> bool {
    if a.inv_inertia == Vec3::ZERO && b.inv_inertia == Vec3::ZERO {
        let p = &mut m.points[0];
        let n = m.normal;
        let mass = 1. / (a.inv_mass + b.inv_mass);
        let speed = (a.velocity - b.velocity).dot(n);
        let normal = (p.normal_impulse + (p.target - speed) * mass).max(0.);
        let changed = normal != p.normal_impulse;
        let delta = n * (normal - p.normal_impulse);
        a.velocity += delta * a.inv_mass;
        b.velocity = b.velocity - delta * b.inv_mass;
        p.normal_impulse = normal;
        let v = a.velocity - b.velocity;
        let f = friction(
            p.friction_impulse - (v - n * v.dot(n)) * mass,
            normal * m.friction,
        );
        let delta = f - p.friction_impulse;
        a.velocity += delta * a.inv_mass;
        b.velocity = b.velocity - delta * b.inv_mass;
        p.friction_impulse = f;
        return changed || delta != Vec3::ZERO;
    }
    if b.dynamic() {
        angular::<true>(a, b, m, mass)
    } else {
        angular::<false>(a, b, m, mass)
    }
}

// An infinite-mass support has a prescribed velocity and no angular
// response. Do not introduce a feedback path through its stored velocity.
fn angular<const DYNAMIC_B: bool>(
    a: &mut Body,
    b: &mut Body,
    m: &mut Manifold,
    mass: &Mass,
) -> bool {
    let n = m.normal;
    let mut changed = false;
    for (p, k) in m.points[..m.len].iter_mut().zip(mass) {
        let [r, s] = p.arms;
        let base = if DYNAMIC_B {
            b.velocity + b.spin.cross(s)
        } else {
            b.velocity
        };
        let v = (a.velocity + a.spin.cross(r)) - base;
        let (normal, f, impulse) = k.project(
            v,
            n,
            m.friction,
            p.target,
            p.normal_impulse,
            p.friction_impulse,
        );
        changed |= impulse.dot(impulse) > k.tolerance;
        a.velocity += impulse * a.inv_mass;
        a.spin += a.inertia(r.cross(impulse));
        if DYNAMIC_B {
            b.velocity = b.velocity - impulse * b.inv_mass;
            b.spin = b.spin - b.inertia(s.cross(impulse));
        }
        p.normal_impulse = normal;
        p.friction_impulse = f;
    }
    changed
}

#[derive(Default, Copy, Clone)]
pub(super) struct Response<V, T> {
    pub normal_delta: V,
    pub normal: T,
    pub tangent: T,
    pub tolerance: T,
}
pub(super) type Mass = [Response<Vec3, f32>; 4];

// The largest eigenvalue of the inverse inertia tensor times the squared
// lever arm bounds its contribution to the velocity change at the contact.
// This gives a direction-independent step for projected Coulomb friction.
pub(super) fn masses(a: &Body, b: &Body, m: &Manifold) -> Mass {
    let mut result = Mass::default();
    if a.inv_inertia == Vec3::ZERO && b.inv_inertia == Vec3::ZERO {
        return result;
    }
    let largest = |v: Vec3| v.x().max(v.y()).max(v.z());
    let [x, y] = [largest(a.inv_inertia), largest(b.inv_inertia)];
    let n = m.normal;
    let mass = a.inv_mass + b.inv_mass;
    for (p, out) in m.points[..m.len].iter().zip(&mut result) {
        let [r, s] = p.arms;
        let response = n * mass + a.inertia(r.cross(n)).cross(r) + b.inertia(s.cross(n)).cross(s);
        let tangent = 1. / (mass + x * r.dot(r) + y * s.dot(s));
        *out = Response {
            normal_delta: response,
            normal: 1. / response.dot(n),
            tangent,
            tolerance: (VELOCITY_TOLERANCE * tangent).powi(2),
        };
    }
    result
}

pub(super) fn friction(f: Vec3, bound: f32) -> Vec3 {
    let size = f.dot(f);
    if size > bound * bound {
        f * (bound / size.sqrt())
    } else {
        f
    }
}

#[inline(always)]
pub(super) fn apply(a: &mut Body, b: &mut Body, [r, s]: [Vec3; 2], impulse: Vec3) {
    a.velocity += impulse * a.inv_mass;
    b.velocity = b.velocity - impulse * b.inv_mass;
    a.spin += a.inertia(r.cross(impulse));
    b.spin = b.spin - b.inertia(s.cross(impulse));
}
