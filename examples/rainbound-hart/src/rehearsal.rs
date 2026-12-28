//! CPU-only smoke test. Use --assets ... --check to exercise actual collisions.
use super::{Result, trail::Ground};
use sashiko::math::Vec3;

pub struct Floor {
    pub wall: bool,
}

pub const CLEAR: Floor = Floor { wall: false };

impl Ground for Floor {
    fn stand(&self, [x, z]: [f32; 2]) -> Result<Vec3> {
        Ok(Vec3::new(x, 0., z))
    }
    fn walk(&self, feet: Vec3, step: Vec3) -> Vec3 {
        feet + step
    }
    fn hit(&self, start: Vec3, step: Vec3) -> Option<Vec3> {
        self.wall.then_some(start + step * 0.2)
    }
}
