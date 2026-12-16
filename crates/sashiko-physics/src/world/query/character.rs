use super::{Bodies, Hit, PhysicsWorld};
use crate::collision::{distance::Round, length, unit};
use sashiko_math::Vec3;

/// Query-only vertical capsule. The game supplies one world displacement per
/// fixed tick including gravity, root motion and any moving support.
pub struct CapsuleMotor {
    radius: f32,
    center: f32,
    clearance: f32,
    step: f32,
    walkable: f32,
    snap: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterMove {
    pub translation: Vec3,
    /// Walkable support at the resolved position. Empty while rising or on a steep slope.
    pub ground: Option<Hit>,
    pub hit_ceiling: bool,
    pub sliding: bool,
}

impl CapsuleMotor {
    /// Lengths in metres. Height includes both hemispheres, slope is in radians from horizontal.
    pub fn new(
        radius: f32,
        height: f32,
        step: f32,
        slope: f32,
        snap: f32,
    ) -> Result<Self, &'static str> {
        if ![radius, height, step, slope, snap]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.
            || height <= 2. * radius
            || step < 0.
            || step >= height
            || !(0.0..std::f32::consts::FRAC_PI_2).contains(&slope)
            || snap < 0.
        {
            return Err("invalid capsule, step, slope or snap");
        }
        Ok(Self {
            radius,
            center: height * 0.5,
            clearance: radius * 0.02,
            step,
            walkable: libm::cosf(slope),
            snap,
        })
    }

    fn at(&self, feet: Vec3) -> Round {
        Round {
            center: feet + Vec3::Y * self.center,
            spine: self.center - self.radius,
            radius: self.radius + self.clearance,
        }
    }

    fn floor(&self, world: &PhysicsWorld, feet: Vec3, depth: f32, bodies: Bodies) -> Option<Hit> {
        world
            .sweep_round(self.at(feet), -Vec3::Y * depth, bodies, false)
            .filter(|h| h.normal.y() >= self.walkable)
    }

    // Part way up a curb the lower hemisphere touches the corner. Its
    // radial normal can be steeper than either tread. Only bridge that gap
    // if the feet are still on the corner and BOTH treads are walkable,
    // within one step of each other. A cliff or steep ramp fails this test.
    fn support(&self, world: &PhysicsWorld, feet: Vec3, probe: f32, bodies: Bodies) -> Option<Hit> {
        let h = world.sweep_round(self.at(feet), -Vec3::Y * probe, bodies, false)?;
        if h.normal.y() >= self.walkable {
            return Some(h);
        }
        if self.step == 0. || h.normal.y() <= 0. || h.point.y() <= feet.y() {
            return None;
        }
        let offset = unit(Vec3::new(h.normal.x(), 0., h.normal.z()))? * self.clearance;
        let down = -Vec3::Y * (self.step + self.clearance);
        let low = world.ray(feet + Vec3::Y * self.clearance, down, bodies)?;
        let high = world.ray(h.point - offset + Vec3::Y * self.step, down, bodies)?;
        (low.normal.y() >= self.walkable
            && high.normal.y() >= self.walkable
            && high.collider == h.collider
            && (high.point.y() - h.point.y()).abs() <= self.clearance
            && high.point.y() - low.point.y() <= self.step + 1.0e-5)
            .then_some(Hit {
                fraction: h.fraction,
                ..high
            })
    }

    // Check headroom, a full support width ahead, and a walkable landing.
    // The lookahead distance never contributes to the actual displacement.
    fn climb(
        &self,
        world: &PhysicsWorld,
        feet: Vec3,
        lateral: Vec3,
        bodies: Bodies,
    ) -> Option<Vec3> {
        if self.step == 0. {
            return None;
        }
        let dir = unit(lateral)?;
        let up = Vec3::Y * self.step;
        let across = dir * (length(lateral) + self.radius);
        if world
            .sweep_round(self.at(feet), up, bodies, false)
            .is_some()
            || world
                .sweep_round(self.at(feet + up), across, bodies, false)
                .is_some()
        {
            return None;
        }
        let landing = self.floor(
            world,
            feet + up + across,
            self.step + self.clearance,
            bodies,
        )?;
        let rise = self.step - landing.fraction * (self.step + self.clearance);
        if rise <= 0. || rise > self.step {
            return None;
        }
        let target = feet + up + lateral;
        let down = world.sweep_round(self.at(target), -up, bodies, false)?;
        Some(target - up * down.fraction)
    }

    /// Does not move any rigid body. Apply only the returned translation.
    pub fn resolve(
        &self,
        world: &PhysicsWorld,
        feet: Vec3,
        delta: Vec3,
        bodies: Bodies,
    ) -> CharacterMove {
        let mut pos = feet;
        let probe = self.clearance * 3.;
        // Resolve a small initial overlap, e.g. a rising platform. Keep the
        // iteration count bounded even when a level edit traps the capsule.
        for _ in 0..4 {
            let Some((depth, n)) = world.penetration(self.at(pos), bodies) else {
                break;
            };
            pos += n * depth;
        }
        let supported = delta.y() <= 0. && self.support(world, pos, probe, bodies).is_some();
        let mut hit_ceiling = false;
        let mut sliding = false;
        let mut left = delta;
        for _ in 0..8 {
            if left.dot(left) < 1.0e-14 {
                break;
            }
            let Some(hit) = world.sweep_round(self.at(pos), left, bodies, false) else {
                pos += left;
                break;
            };
            pos += left * hit.fraction;
            left = left * (1. - hit.fraction);
            let normal = hit.normal;
            let y = normal.y();
            hit_ceiling |= y < -0.5 && delta.y() > 0.;
            let lateral = Vec3::new(left.x(), 0., left.z());
            if supported
                && y < self.walkable
                && y >= 0.
                && lateral.dot(normal) < 0.
                && let Some(stepped) = self.climb(world, pos, lateral, bodies)
            {
                pos = stepped;
                break;
            }
            let projected = left - normal * left.dot(normal).min(0.);
            left = if y >= self.walkable && lateral == Vec3::ZERO {
                // Gravity alone cannot move a planted character downhill.
                Vec3::ZERO
            } else if y > 0. && y < self.walkable && projected.y() > left.y().max(0.) {
                // Prevent horizontal input from lifting us up an unwalkable slope.
                let h = unit(Vec3::new(normal.x(), 0., normal.z())).unwrap_or(Vec3::ZERO);
                left - h * left.dot(h).min(0.)
            } else {
                sliding |= y > 0. && y < self.walkable && projected.y() < 0.;
                projected
            };
            // Separating by a tiny fraction of the skin avoids repeating a
            // zero-time impact on a tangent after rounding the hit position.
            pos += normal * (self.clearance * 0.001);
        }
        let mut ground = None;
        if delta.y() <= 0. {
            if supported
                && self.snap > 0.
                && let Some(h) = self.floor(world, pos, self.snap, bodies)
            {
                pos = pos - Vec3::Y * (self.snap * h.fraction);
            }
            // Never keep a contact from before sliding off a ledge.
            ground = self.support(world, pos, probe, bodies);
        }
        CharacterMove {
            translation: pos - feet,
            ground,
            hit_ceiling,
            sliding: sliding && ground.is_none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BodyKind;
    use sashiko_math::Pose3;

    #[test]
    fn land_on_a_slope_jump_and_unload_the_ground() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let mesh = [
            Vec3::new(-4., -1., -4.),
            Vec3::new(0., 0., 4.),
            Vec3::new(4., 1., -4.),
        ];
        assert!(
            world
                .add_static_mesh(Pose3::IDENTITY, &mesh, &[[0, 1, 3]])
                .is_err()
        );
        assert!(
            world
                .add_static_mesh(Pose3::IDENTITY, &mesh, &[[0, 0, 2]])
                .is_err()
        );
        let (floor, id) = world
            .add_static_mesh(Pose3::IDENTITY, &mesh, &[[0, 1, 2]])
            .unwrap();
        world.synchronize();
        let motor = CapsuleMotor::new(0.3, 1.8, 0.25, 0.8, 0.2).unwrap();
        let land = motor.resolve(&world, Vec3::Y, -Vec3::Y * 1.1, Bodies::All);
        let ground = land.ground.unwrap();
        assert_eq!(ground.collider, id);
        assert!(ground.normal.y() > 0.95 && ground.normal.x() < -0.2);
        let feet = Vec3::Y + land.translation;
        let uphill = motor.resolve(&world, feet, Vec3::X * 0.5 - Vec3::Y * 0.02, Bodies::Fixed);
        assert!(uphill.translation.y() > 0.08 && uphill.ground.is_some());
        let jump = motor.resolve(&world, feet, Vec3::Y * 0.1, Bodies::All);
        assert!(jump.translation.y() > 0.09 && jump.ground.is_none());
        world.remove_body(floor).unwrap();
        world
            .add_box(
                Pose3::from_translation(Vec3::Y * 5.),
                Vec3::ONE,
                BodyKind::Fixed,
            )
            .unwrap();
        world.synchronize();
        assert!(world.pose(floor).is_err());
        assert!(world.remove_body(floor).is_err());
        assert!(
            motor
                .resolve(&world, feet, -Vec3::Y, Bodies::All)
                .translation
                .y()
                < -0.99
        );
    }

    #[test]
    fn climb_a_step_stop_at_a_wall_and_hit_the_ceiling() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        for (origin, half) in [
            ([0., -1., 0.], [5., 1., 2.]),
            ([2., 0.075, 0.], [1.5, 0.075, 2.]),
            ([3., 1., 0.], [0.1, 1., 2.]),
            ([0., 2.5, 0.], [5., 0.1, 2.]),
        ] {
            world
                .add_box(
                    Pose3::from_translation(origin.into()),
                    half.into(),
                    BodyKind::Fixed,
                )
                .unwrap();
        }
        world.synchronize();
        let motor = CapsuleMotor::new(0.3, 1.8, 0.25, 0.8, 0.2).unwrap();
        let mut feet = Vec3::Y * 0.01;
        for _ in 0..80 {
            feet += motor
                .resolve(&world, feet, Vec3::new(0.05, -0.01, 0.), Bodies::All)
                .translation;
        }
        assert!(
            (2.5..2.61).contains(&feet.x()) && (0.15..0.17).contains(&feet.y()),
            "{feet:?}"
        );
        let jump = motor.resolve(&world, feet, Vec3::Y, Bodies::All);
        assert!(jump.hit_ceiling && jump.translation.y() < 0.45);
    }
}
