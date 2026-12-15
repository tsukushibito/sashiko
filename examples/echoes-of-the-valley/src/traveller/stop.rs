//! Resolve a stop on a riser before locking the feet to the treads.
//! The controller must make the same decision on the simulation and display rigs.
use super::{Traveller, WALK};
use sashiko::{
    math::Vec3,
    physics::{Bodies, ColliderId, Hit, PhysicsWorld},
    space::{MotionInput, ThirdPerson},
};

#[derive(Default)]
pub(super) struct Stop {
    moving: bool,
    velocity: [f32; 2],
    target: Option<Landing>,
}

/// One fixed destination, selected only at input release. This prevents
/// repeatedly choosing between the two treads as the capsule rolls over the lip.
struct Landing {
    direction: Vec3,
    center: Vec3,
    surface: ColliderId,
    ticks: u8,
    arrived: bool,
    stance: Option<Stance>,
}

struct Stance {
    support: usize,
    leading: bool,
}

pub(super) struct Placement {
    pub point: Vec3,
    pub surface: ColliderId,
    pub weight: f32,
    pub swing: bool,
}

impl Stop {
    pub(super) fn observe(&mut self, v: Vec3) {
        self.velocity = [v.x(), v.z()];
    }

    // Keep the loaded boot near its contact, and land the swinging boot
    // alongside it. Retain a short stagger in the final stance.
    pub(super) fn placement(&self, leg: usize, position: Vec3) -> Option<Placement> {
        let goal = self.target.as_ref()?;
        let stance = goal.stance.as_ref()?;
        let remaining = (goal.center - position).dot(goal.direction);
        let side = Vec3::Y.cross(goal.direction) * if leg == 0 { 0.10 } else { -0.10 };
        let bearing = leg == stance.support;
        let offset = match (stance.leading, bearing) {
            (true, true) => 0.070,
            (true, false) => -0.055,
            (false, true) => -0.080,
            (false, false) => 0.020,
        };
        let weight = if bearing {
            (0.33 - remaining) / 0.09
        } else {
            (0.30 - remaining) / 0.16
        };
        Some(Placement {
            point: goal.center + side + goal.direction * offset,
            surface: goal.surface,
            weight,
            swing: !bearing,
        })
    }
}

impl Traveller {
    pub(crate) fn balance(
        &mut self,
        world: &PhysicsWorld,
        position: Vec3,
        driver: &ThirdPerson,
        mut input: MotionInput,
    ) -> MotionInput {
        let moving = input.axes != [0.; 2];
        let released = std::mem::replace(&mut self.stop.moving, moving) && !moving;
        let [x, z] = self.stop.velocity;
        let velocity = Vec3::new(x, 0., z);
        if moving
            || input.jump
            || input.dodge
            || driver.rolling() != 0
            || driver.support().is_none()
        {
            self.stop.target = None;
            return input;
        }
        if released {
            self.stop.target = Landing::plan(world, position, velocity);
            // Only the visual foot order depends on the rig. A planted
            // foot may already be in front when braking late in the step.
            if let Some(goal) = &mut self.stop.target
                && goal.direction.dot(crate::dir(self.heading)) > 0.97
                && goal.center.y() > position.y() - 0.01
            {
                let mut error = f32::INFINITY;
                for (index, foot) in self.feet.feet().enumerate() {
                    let distance = (foot.sole - goal.center).dot(goal.direction);
                    let score = (foot.sole.y() - goal.center.y()).abs() + 0.5 * distance.abs();
                    if score < error {
                        error = score;
                        goal.stance = Some(Stance {
                            support: index,
                            leading: distance > 0.,
                        });
                    }
                }
            }
        }
        if let Some(goal) = &mut self.stop.target {
            let left = (goal.center - position).dot(goal.direction);
            goal.arrived |= left <= 0.002;
            // Never bank displacement against an obstacle or a streaming
            // boundary. Losing a support also invalidates the planned stance.
            let blocked = !goal.arrived && goal.ticks > 0 && velocity.length() < 0.001;
            if goal.ticks >= 52 || blocked || !goal.supported(world) {
                self.stop.target = None;
            } else {
                goal.ticks += 1;
                if !goal.arrived {
                    let speed = (left * 12.).min(WALK * 0.82);
                    let v = goal.direction * speed;
                    input.stop_velocity = [v.x(), v.z()];
                }
            }
        }
        input
    }
}

fn floor(world: &PhysicsWorld, point: Vec3) -> Option<Hit> {
    world
        .ray(point + Vec3::Y * 0.40, -Vec3::Y * 0.80, Bodies::Fixed)
        .filter(|h| h.normal.y() > 0.96)
}

impl Landing {
    fn supported(&self, world: &PhysicsWorld) -> bool {
        floor(world, self.center).is_some_and(|h| {
            h.collider == self.surface && (h.point.y() - self.center.y()).abs() < 0.01
        })
    }

    fn plan(world: &PhysicsWorld, position: Vec3, velocity: Vec3) -> Option<Self> {
        let speed = velocity.length();
        if !(0.08..=3.35).contains(&speed) {
            return None;
        }
        let travel = velocity / speed;
        let a = floor(world, position - travel * 0.34)?;
        let b = floor(world, position + travel * 0.33)?;
        let up = a.point.y() < b.point.y();
        let (low, high) = if up { (a, b) } else { (b, a) };
        let rise = high.point.y() - low.point.y();
        if !(0.04..=0.35).contains(&rise) {
            return None;
        }
        // Require two treads and an actual riser. A hill, a wall and the
        // edge of a cliff must all retain normal stopping behaviour.
        let face = world.ray(
            low.point + Vec3::Y * (0.5 * rise),
            high.point - low.point - Vec3::Y * rise,
            Bodies::Fixed,
        )?;
        if face.normal.y().abs() > 0.15 || face.collider != high.collider {
            return None;
        }
        let inward = Vec3::new(-face.normal.x(), 0., -face.normal.z()).normalize_or_zero();
        let edge = (face.point - position).dot(inward);
        if travel.dot(inward).abs() < 0.65 || !(-0.055..0.235).contains(&edge) {
            return None;
        }
        // In the neutral stance the measured mass projects close to the
        // capsule axis. Approximate its forward excursion over 0.30 s
        // (pendulum time scale for a hip height near 0.9 m). Account for
        // the forefoot and remaining vertical reach when choosing a tread.
        let projected = velocity.dot(inward) * 0.30 - edge;
        let depth = position.y() - low.point.y();
        let top = if up {
            if edge > 0. && depth < 0.007 {
                return None;
            }
            projected > -0.19 || depth > 0.17
        } else {
            edge < -0.030
        };
        // Reserve heel room above the edge or toe room below it.
        let distance = edge + if top { 0.105 } else { -0.265 };
        if !(0.005..=0.34).contains(&distance.abs()) {
            return None;
        }
        let expected = if top { high } else { low };
        let center = position + inward * distance + Vec3::Y * (expected.point.y() - position.y());
        let across = Vec3::Y.cross(inward) * 0.15;
        let far = inward * if top { 0.23 } else { -0.15 };
        let near = inward * if top { -0.08 } else { 0.22 };
        for end in [near, far] {
            for side in [-across, across] {
                let hit = floor(world, center + end + side)?;
                if (hit.point.y() - center.y()).abs() > 0.025 {
                    return None;
                }
            }
        }
        Some(Self {
            direction: inward * distance.signum(),
            center,
            surface: expected.collider,
            ticks: 0,
            arrived: false,
            stance: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traveller::{Result, tests::level_ground};
    use sashiko::{math::Pose3, physics::BodyKind};

    #[test]
    fn no_final_step_on_a_flat_floor_wall_or_narrow_ledge() -> Result<()> {
        for (height, width) in [(0., 2.), (0.8, 2.), (0.20, 0.16)] {
            let (mut world, _) = level_ground()?;
            if height > 0. {
                world.add_box(
                    Pose3::from_translation(Vec3::new(width * 0.5, height * 0.5, 0.)),
                    Vec3::new(width * 0.5, height * 0.5, 1.),
                    BodyKind::Fixed,
                )?;
            }
            let p = Vec3::new(-0.13, 0.18, 0.);
            assert!(Landing::plan(&world, p, Vec3::X * 0.6).is_none());
        }
        Ok(())
    }

    #[test]
    fn finishing_the_step_yields_to_input_and_cannot_resume_after_a_veto() -> Result<()> {
        let (mut world, mut driver) = level_ground()?;
        let (body, _) = world.add_box(
            Pose3::from_translation(Vec3::new(0., 0.09, -5.6)),
            Vec3::new(1.4, 0.11, 1.6),
            BodyKind::Fixed,
        )?;
        let mut actor = Traveller::new(0.);
        let mut p = Vec3::ZERO;
        let walk = MotionInput {
            axes: [0., super::WALK / 3.3],
            ..Default::default()
        };
        for _ in 0..193 {
            let input = actor.balance(&world, p, &driver, walk);
            let resolved = driver.step(&world, &mut p, input, None, |_| true);
            actor.advance(&world, p, &driver, resolved, false)?;
        }
        let idle = MotionInput::default();
        let release = actor.balance(&world, p, &driver, idle);
        assert!(release.stop_velocity[1] < 0.);
        let blocked = driver.step(&world, &mut p, release, None, |_| false);
        actor.advance(&world, p, &driver, blocked, false)?;
        assert_eq!(
            actor.balance(&world, p, &driver, idle).stop_velocity,
            [0.; 2]
        );

        for input in [
            MotionInput {
                axes: [0., -1.],
                ..idle
            },
            MotionInput { jump: true, ..idle },
            MotionInput {
                dodge: true,
                ..idle
            },
        ] {
            actor.balance(&world, p, &driver, walk);
            actor.stop.observe(-Vec3::Z * 0.6);
            assert!(actor.balance(&world, p, &driver, idle).stop_velocity[1] < 0.);
            assert_eq!(
                actor.balance(&world, p, &driver, input).stop_velocity,
                [0.; 2]
            );
        }
        actor.balance(&world, p, &driver, walk);
        let _ = actor.balance(&world, p, &driver, idle);
        world.remove_body(body)?;
        assert_eq!(
            actor.balance(&world, p, &driver, idle).stop_velocity,
            [0.; 2]
        );
        Ok(())
    }
}
