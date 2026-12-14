use crate::{
    gameplay::ActionWindow,
    math::Vec3,
    physics::{Bodies, CapsuleMotor, ColliderId, PhysicsWorld},
};
use std::{f32::consts::FRAC_PI_2, sync::Arc};

/// Speeds in metres/second, gravity in metres/second². Timers use fixed ticks.
/// Set tick_hz to the physics world's fixed rate.
#[derive(Clone, Copy, Debug)]
pub struct MotionSettings {
    pub tick_hz: u16,
    pub walk: f32,
    pub run: f32,
    pub jump: f32,
    pub gravity: f32,
    pub terminal_speed: f32,
    pub turn_fraction: f32,
    pub roll_recovery: u8,
    pub grace: u8,
}
impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            tick_hz: 60,
            walk: 3.3,
            run: 6.2,
            jump: 7.,
            gravity: 19.,
            terminal_speed: 24.,
            turn_fraction: 0.28,
            roll_recovery: 42,
            grace: 4,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct MotionInput {
    pub axes: [f32; 2],
    pub camera_yaw: f32,
    pub look_at: Option<Vec3>,
    pub sprint: bool,
    pub jump: bool,
    pub dodge: bool,
}

/// A clip's local displacement for a single controller tick. Gravity remains
/// with the capsule. Positive heading turns +Z towards the actor's left.
#[derive(Clone, Copy, Default, Debug)]
pub struct RollStep {
    pub left: f32,
    pub forward: f32,
    pub yaw: f32,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct MotionStep {
    /// Actual displacement after collision, excluding transport by a platform.
    pub travel: Vec3,
    pub started_dodge: bool,
}

pub struct ThirdPerson {
    motor: CapsuleMotor,
    settings: MotionSettings,
    face: f32,
    support: Option<ColliderId>,
    fall: f32,
    jump: ActionWindow,
    dodge: ActionWindow,
    rolling: u8,
    roll_face: f32,
    roll: Arc<[RollStep]>,
}

impl ThirdPerson {
    pub fn new(
        motor: CapsuleMotor,
        face: f32,
        settings: MotionSettings,
        roll: Arc<[RollStep]>,
    ) -> Result<Self, &'static str> {
        let s = settings;
        if s.tick_hz == 0
            || !face.is_finite()
            || roll.is_empty()
            || usize::from(s.roll_recovery) < roll.len()
            || roll.iter().any(|step| {
                ![step.forward, step.left, step.yaw]
                    .iter()
                    .all(|v| v.is_finite())
            })
            || !(0.0..=1.).contains(&s.turn_fraction)
            || ![s.walk, s.run, s.jump, s.gravity, s.terminal_speed]
                .into_iter()
                .all(|v| v.is_finite() && v > 0.)
        {
            return Err("invalid character motion settings");
        }
        Ok(Self {
            motor,
            settings,
            face,
            support: None,
            fall: 0.,
            jump: ActionWindow::default(),
            dodge: ActionWindow::default(),
            rolling: 0,
            roll_face: face,
            roll,
        })
    }
    pub fn facing(&self) -> f32 {
        self.face
    }
    pub fn support(&self) -> Option<ColliderId> {
        self.support
    }
    pub fn rolling(&self) -> u8 {
        self.rolling
    }
    /// A locked target may differ from the committed dodge direction.
    pub fn movement_facing(&self) -> f32 {
        if self.rolling > 0 {
            self.roll_face
        } else {
            self.face
        }
    }

    /// A teleport breaks support, buffered actions and the old stride.
    pub fn reset(&mut self) {
        self.fall = 0.;
        self.support = None;
        self.jump = ActionWindow::default();
        self.dodge = ActionWindow::default();
        self.rolling = 0;
        self.roll_face = self.face;
    }

    /// Update after moving platforms and synchronizing broad phase. Supply the
    /// platform's translation since the last tick. Veto horizontal motion at
    /// streaming boundaries while still applying gravity.
    pub fn step(
        &mut self,
        world: &PhysicsWorld,
        feet: &mut Vec3,
        input: MotionInput,
        platform: Option<(ColliderId, Vec3)>,
        allowed: impl FnOnce(Vec3) -> bool,
    ) -> MotionStep {
        let s = self.settings;
        let hz = f32::from(s.tick_hz);
        let forward = |yaw: f32| Vec3::new(yaw.sin(), 0., -yaw.cos());
        let angle = |d: Vec3| d.x().atan2(-d.z());
        let f = forward(input.camera_yaw);
        let motion = f * input.axes[1] + Vec3::new(-f.z(), 0., f.x()) * input.axes[0];
        let direction = motion.normalize_or_zero();
        let mut delta =
            direction * (motion.length().min(1.) * if input.sprint { s.run } else { s.walk } / hz);
        self.rolling = self.rolling.saturating_sub(1);
        let supported = self.support.is_some();
        let started_dodge = self.dodge.tick(
            input.dodge,
            supported && self.rolling == 0,
            s.grace,
            s.roll_recovery,
        );
        if started_dodge {
            self.rolling = self.roll.len() as u8;
            self.roll_face = if direction == Vec3::ZERO {
                self.face + FRAC_PI_2
            } else {
                angle(direction)
            };
        }
        if self.rolling > 0 {
            let step = self.roll[self.roll.len() - usize::from(self.rolling)];
            let f = forward(self.roll_face);
            delta = f * step.forward + Vec3::Y.cross(f) * step.left;
            self.roll_face -= step.yaw;
        }
        if let Some(target) = input.look_at {
            self.face = angle(target - *feet);
        } else if delta != Vec3::ZERO {
            let turn = angle(delta) - self.face;
            self.face += turn.sin().atan2(turn.cos()) * s.turn_fraction;
        }
        if self
            .jump
            .tick(input.jump, supported && self.rolling == 0, s.grace, 0)
        {
            self.fall = s.jump;
        }
        self.fall = (self.fall - s.gravity / hz).max(-s.terminal_speed);
        let mut carry = platform
            .filter(|(id, _)| Some(*id) == self.support && self.fall <= 0.)
            .map_or(Vec3::ZERO, |(_, v)| v);
        if !allowed(*feet + delta + carry) {
            delta = Vec3::ZERO;
            carry = Vec3::ZERO;
        }
        let step = self.motor.resolve(
            world,
            *feet,
            delta + carry + Vec3::Y * (self.fall / hz),
            Bodies::Fixed,
        );
        *feet += step.translation;
        self.support = step.ground.map(|h| h.collider);
        if self.support.is_some() || step.hit_ceiling {
            self.fall = 0.;
        }
        MotionStep {
            travel: step.translation - carry,
            started_dodge,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{math::Pose3, physics::BodyKind};
    #[test]
    fn authored_turn_changes_next_step_and_clipped_motion_is_never_replayed() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        world
            .add_box(
                Pose3::from_translation(-Vec3::Y),
                Vec3::new(4., 1., 4.),
                BodyKind::Fixed,
            )
            .unwrap();
        world
            .add_box(
                Pose3::from_translation(Vec3::new(-0.68, 1., 0.)),
                Vec3::new(0.1, 1., 2.),
                BodyKind::Fixed,
            )
            .unwrap();
        let mut driver = ThirdPerson::new(
            CapsuleMotor::new(0.32, 1.78, 0.38, 0.85, 0.36).unwrap(),
            0.,
            MotionSettings::default(),
            Arc::from([
                RollStep {
                    forward: 0.2,
                    yaw: FRAC_PI_2,
                    left: 0.,
                },
                RollStep {
                    forward: 0.7,
                    ..Default::default()
                },
            ]),
        )
        .unwrap();
        let mut feet = Vec3::ZERO;
        driver.step(&world, &mut feet, MotionInput::default(), None, |_| true);
        let first = driver.step(
            &world,
            &mut feet,
            MotionInput {
                axes: [0., 1.],
                dodge: true,
                ..Default::default()
            },
            None,
            |_| true,
        );
        assert!(first.started_dodge && (feet.z() + 0.2).abs() < 0.001);
        let second = driver.step(&world, &mut feet, MotionInput::default(), None, |_| true);
        assert!((-0.28..-0.2).contains(&second.travel.x()));
        let x = feet.x();
        driver.step(&world, &mut feet, MotionInput::default(), None, |_| true);
        assert!((feet.x() - x).abs() < 0.001);
    }
    #[test]
    fn passenger_stays_planted_until_jump_and_resets_on_teleport() {
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let (body, support) = world
            .add_box(
                Pose3::from_translation(-Vec3::Y),
                Vec3::new(5., 1., 5.),
                BodyKind::Fixed,
            )
            .unwrap();
        world.synchronize();
        let mut driver = ThirdPerson::new(
            CapsuleMotor::new(0.32, 1.78, 0.38, 0.85, 0.36).unwrap(),
            0.,
            MotionSettings::default(),
            Arc::from([RollStep {
                forward: 0.1,
                ..Default::default()
            }]),
        )
        .unwrap();
        let mut feet = Vec3::Y * 0.02;
        for _ in 0..6 {
            driver.step(&world, &mut feet, MotionInput::default(), None, |_| true);
        }
        assert_eq!(driver.support(), Some(support));
        let drift = Vec3::X * 0.2;
        world.set_translation(body, drift - Vec3::Y).unwrap();
        world.synchronize();
        let passenger = driver.step(
            &world,
            &mut feet,
            MotionInput::default(),
            Some((support, drift)),
            |_| true,
        );
        assert!((feet.x() - 0.2).abs() < 0.005);
        assert!(passenger.travel.x().abs() < 0.005);
        let input = MotionInput {
            jump: true,
            ..Default::default()
        };
        driver.step(&world, &mut feet, input, Some((support, drift)), |_| true);
        assert!(feet.y() > 0.1 && (feet.x() - 0.2).abs() < 0.005);
        driver.reset();
        assert_eq!(driver.support(), None);
    }
}
