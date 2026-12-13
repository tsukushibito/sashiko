use super::{Bodies, Hit, PhysicsWorld, Vec3, r, vector};
use rapier3d::control::{
    CharacterAutostep, CharacterLength::Absolute, KinematicCharacterController,
};

/// Vertical, query-only capsule. Positions refer to the bottom of the capsule.
/// The game supplies one world displacement per fixed tick, including gravity and root motion.
pub struct CapsuleMotor {
    shape: r::Capsule,
    center: Vec3,
    controller: KinematicCharacterController,
    clearance: f32,
}

#[derive(Clone, Copy, Debug)]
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
        let clearance = radius * 0.02;
        Ok(Self {
            shape: r::Capsule::new_y(height * 0.5 - radius, radius),
            center: Vec3::Y * (height * 0.5),
            controller: KinematicCharacterController {
                offset: Absolute(clearance),
                max_slope_climb_angle: slope,
                min_slope_slide_angle: slope,
                autostep: (step > 0.).then_some(CharacterAutostep {
                    max_height: Absolute(step),
                    min_width: Absolute(radius),
                    include_dynamic_bodies: false,
                }),
                snap_to_ground: (snap > 0.).then_some(Absolute(snap)),
                ..Default::default()
            },
            clearance,
        })
    }

    /// Does not move any rigid body. Apply only the returned translation to the game state.
    pub fn resolve(
        &self,
        world: &PhysicsWorld,
        feet: Vec3,
        delta: Vec3,
        bodies: Bodies,
    ) -> CharacterMove {
        let queries = world.backend.query_pipeline_with_filter(bodies.filter());
        let mut hit_ceiling = false;
        let position = feet + self.center;
        let movement = self.controller.move_shape(
            world.backend.integration_parameters.dt,
            &queries,
            &self.shape,
            &r::Pose::from_translation(vector(position)),
            vector(delta),
            |contact| {
                hit_ceiling |= contact.hit.normal1.y < -0.5 && delta.y() > 0.;
            },
        );
        let translation: Vec3 = movement.translation.to_array().into();
        // Only the support under the final capsule counts, not a contact before sliding off a ledge.
        let ground = if delta.y() <= 0. {
            world
                .sweep(
                    position + translation,
                    -Vec3::Y * (self.clearance * 3.),
                    &self.shape,
                    bodies,
                    false,
                )
                .filter(|hit| hit.normal.y() >= self.controller.max_slope_climb_angle.cos())
        } else {
            None
        };
        CharacterMove {
            translation,
            ground,
            hit_ceiling,
            sliding: movement.is_sliding_down_slope,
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
        world.add_box(
            Pose3::from_translation(Vec3::Y * 5.),
            Vec3::ONE,
            BodyKind::Fixed,
        );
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
            world.add_box(
                Pose3::from_translation(origin.into()),
                half.into(),
                BodyKind::Fixed,
            );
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
