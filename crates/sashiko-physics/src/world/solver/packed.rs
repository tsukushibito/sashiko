//! Four independent vectors with each XYZ component held in a SIMD register.
//! Dot and cross products use the scalar order inside each lane.
use super::{Vec3, impulse::Vector};
use glam::Vec4;
use std::array::from_fn;

#[derive(Default, Clone, Copy)]
pub(super) struct Vectors(pub(super) [Vec4; 3]);
impl Vectors {
    pub(super) fn gather(values: [Vec3; 4]) -> Self {
        Self(from_fn(|i| Vec4::from_array(values.map(|v| v[i]))))
    }
    pub(super) fn get(self, lane: usize) -> Vec3 {
        self.0.map(|s| s[lane]).into()
    }
    pub(super) fn cross(self, rhs: Self) -> Self {
        let [x, y, z] = self.0;
        let [a, b, c] = rhs.0;
        Self([y * c - z * b, z * a - x * c, x * b - y * a])
    }
}
impl std::ops::Add for Vectors {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(from_fn(|i| self.0[i] + rhs.0[i]))
    }
}
impl std::ops::Sub for Vectors {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(from_fn(|i| self.0[i] - rhs.0[i]))
    }
}
impl std::ops::Mul<Vec4> for Vectors {
    type Output = Self;
    fn mul(self, scale: Vec4) -> Self {
        Self(self.0.map(|s| s * scale))
    }
}
impl Vector for Vectors {
    type Scalar = Vec4;
    fn dot(self, rhs: Self) -> Vec4 {
        let [x, y, z] = self.0;
        let [a, b, c] = rhs.0;
        x * a + y * b + z * c
    }
    fn project_friction(self, bound: Vec4) -> Self {
        let size = self.dot(self);
        let outside = size.cmpgt(bound * bound);
        if !outside.any() {
            return self;
        }
        let scale = bound / Vec4::select(outside, size, Vec4::ONE).map(f32::sqrt);
        Self(self.0.map(|s| Vec4::select(outside, s * scale, s)))
    }
}
