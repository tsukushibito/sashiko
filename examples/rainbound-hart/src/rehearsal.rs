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
        if self.wall {
            return Some(start + step * 0.2);
        }
        if step.y() < 0. && start.y() >= 0. && start.y() + step.y() <= 0. {
            Some(start + step * (-start.y() / step.y()))
        } else {
            None
        }
    }
    fn boom(&self, pivot: Vec3, goal: Vec3, _: f32) -> Vec3 {
        self.hit(pivot, goal - pivot).unwrap_or(goal)
    }
    fn brush(&self) -> crate::game::sight::Brush {
        Default::default()
    }
}
