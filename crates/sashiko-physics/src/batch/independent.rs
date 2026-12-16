//! Integer motion for independent effects. The body carries its complete
//! state between submissions, including across a backend change.
use crate::PhysicsError;
use sashiko_math::{Aabb3, Vec3};

const SCALE: f32 = 65536.;
const EDGE: i32 = 1 << 29;
const SPEED: i32 = 1 << 22;

fn quantize(v: Vec3, limit: i32) -> Result<[i32; 3], PhysicsError> {
    let components = (v * SCALE).to_array();
    if !components.into_iter().all(|x| x.abs() <= limit as f32) {
        return Err(PhysicsError::InvalidParameter);
    }
    Ok(components.map(|x| x.round() as i32))
}

fn vector(v: [i32; 3]) -> Vec3 {
    v.map(|x| x as f32 / SCALE).into()
}

/// One translation-only box in a fixed axis-aligned enclosure. Boxes do
/// not interact with each other or feed impulses back into PhysicsWorld.
/// Coordinates use 1/65536 m units; coefficient units are 1/256.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndependentBox {
    pub(super) position: [i32; 3],
    pub(super) velocity: [i32; 3],
    pub(super) lower: [i32; 3],
    pub(super) upper: [i32; 3],
    pub(super) gravity: i32,
    pub(super) bounce: i32,
    pub(super) drag: i32,
    pub(super) faces: u32,
}

impl IndependentBox {
    /// Supply velocity in metres per tick and Y acceleration in metres per
    /// tick squared. The centre may travel within ±8192 m and at most 64 m
    /// per axis per tick. The new velocity is clamped after gravity.
    /// Bounce and loss of tangential speed on landing are in `0..=1`.
    pub fn new(
        body: Aabb3,
        enclosure: Aabb3,
        velocity: Vec3,
        gravity_y: f32,
        restitution: f32,
        floor_drag: f32,
    ) -> Result<Self, PhysicsError> {
        if !(0. ..=1.).contains(&restitution)
            || !(0. ..=1.).contains(&floor_drag)
            || body.half_extents().to_array().iter().any(|x| *x <= 0.)
        {
            return Err(PhysicsError::InvalidParameter);
        }
        let position = quantize(body.center(), EDGE)?;
        let lower = quantize(enclosure.min() + body.half_extents(), EDGE)?;
        let upper = quantize(enclosure.max() - body.half_extents(), EDGE)?;
        if (0..3).any(|i| lower[i] >= upper[i] || !(lower[i]..=upper[i]).contains(&position[i])) {
            return Err(PhysicsError::InvalidGeometry);
        }
        Ok(Self {
            position,
            velocity: quantize(velocity, SPEED)?,
            lower,
            upper,
            gravity: quantize(Vec3::Y * gravity_y, SPEED)?[1],
            bounce: (restitution * 256.).round() as i32,
            drag: (floor_drag * 256.).round() as i32,
            faces: 0,
        })
    }

    pub fn center(self) -> Vec3 {
        vector(self.position)
    }
    pub fn velocity_per_tick(self) -> Vec3 {
        vector(self.velocity)
    }
    /// Exact centre and velocity in fixed-point units, before conversion for display.
    pub fn fixed_motion(self) -> [[i32; 3]; 2] {
        [self.position, self.velocity]
    }
    /// Six low bits describe impacts this tick, in -X,+X,-Y,+Y,-Z,+Z order.
    pub fn impact_faces(self) -> u32 {
        self.faces
    }

    /// Use the same integer operations and signed truncation as the Compute kernel.
    pub(super) fn advance(&mut self) {
        self.velocity[1] = (self.velocity[1] + self.gravity).clamp(-SPEED, SPEED);
        self.faces = 0;
        for axis in 0..3 {
            let v = self.velocity[axis];
            let q = self.position[axis] + v;
            self.position[axis] = q.clamp(self.lower[axis], self.upper[axis]);
            let lower = q <= self.lower[axis] && v < 0;
            let upper = q >= self.upper[axis] && v > 0;
            if lower || upper {
                self.faces |= 1 << (2 * axis + usize::from(upper));
                self.velocity[axis] = -(v * self.bounce) / 256;
            }
        }
        if self.faces & 4 != 0 {
            for i in [0, 2] {
                self.velocity[i] = self.velocity[i] * (256 - self.drag) / 256;
            }
        }
    }
}
