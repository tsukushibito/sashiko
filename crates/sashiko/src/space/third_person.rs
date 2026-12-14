use crate::{
    gameplay::ActionWindow,
    math::Vec3,
    physics::{Bodies, CapsuleMotor, ColliderId, PhysicsWorld},
};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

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
    pub roll_ticks: u8,
    pub roll_recovery: u8,
    pub roll_speed: [f32; 2],
    pub grace: u8,
    pub stride_radians_per_metre: f32,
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
            roll_ticks: 24,
            roll_recovery: 42,
            roll_speed: [4.5, 11.7],
            grace: 4,
            stride_radians_per_metre: 2.7,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionEvent {
    None,
    Dodge,
    Footstep,
}

/// Skeleton-independent animation inputs. Advance by resolved travel relative to the
/// supporting body, so a stationary passenger does not walk in place.
#[derive(Default, Clone, Copy, Debug)]
pub struct Gait {
    phase: f32,
    pub weight: f32,
    pub roll: f32,
    pub grounded: bool,
}
impl Gait {
    pub fn bob(self) -> f32 {
        (2. * self.phase).sin() * self.weight
    }
    /// Sign -1 for the left foot, +1 for the right. Both weights are dimensionless.
    pub fn leg(self, side: f32) -> (f32, f32) {
        let (sin, cos) = self.phase.sin_cos();
        (
            sin * self.weight * side,
            (-cos * side).max(0.) * self.weight,
        )
    }

    /// Project a desired foot position along Y onto the nearest walk surface.
    pub fn plant(
        self,
        world: &PhysicsWorld,
        foot: Vec3,
        clearance: f32,
        lift: f32,
        airborne: f32,
    ) -> Vec3 {
        let offset = if self.grounded {
            let ground = world.ray(foot + Vec3::Y * 0.5, -Vec3::Y * 0.9, Bodies::Fixed);
            ground.map_or(0., |h| h.point.y() - foot.y()) + lift
        } else {
            airborne
        };
        foot + Vec3::Y * (offset + clearance)
    }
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
    roll_dir: Vec3,
    gait: Gait,
}

impl ThirdPerson {
    pub fn new(
        motor: CapsuleMotor,
        face: f32,
        settings: MotionSettings,
    ) -> Result<Self, &'static str> {
        let s = settings;
        if s.tick_hz == 0
            || !face.is_finite()
            || s.roll_ticks == 0
            || s.roll_recovery < s.roll_ticks
            || !(0.0..=1.).contains(&s.turn_fraction)
            || ![
                s.walk,
                s.run,
                s.jump,
                s.gravity,
                s.terminal_speed,
                s.roll_speed[0],
                s.roll_speed[1],
                s.stride_radians_per_metre,
            ]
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
            roll_dir: Vec3::ZERO,
            gait: Gait::default(),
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
    pub fn gait(&self) -> Gait {
        self.gait
    }

    /// A teleport breaks support, buffered actions and the old stride.
    pub fn reset(&mut self) {
        self.fall = 0.;
        self.support = None;
        self.jump = ActionWindow::default();
        self.dodge = ActionWindow::default();
        self.rolling = 0;
        self.gait = Gait::default();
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
    ) -> MotionEvent {
        let s = self.settings;
        let hz = f32::from(s.tick_hz);
        let forward = |yaw: f32| Vec3::new(yaw.sin(), 0., -yaw.cos());
        let angle = |d: Vec3| d.x().atan2(-d.z());
        let f = forward(input.camera_yaw);
        let motion = f * input.axes[1] + Vec3::new(-f.z(), 0., f.x()) * input.axes[0];
        let direction = motion.normalize_or_zero();
        let mut delta =
            direction * (motion.length().min(1.) * if input.sprint { s.run } else { s.walk } / hz);
        let mut event = MotionEvent::None;
        self.rolling = self.rolling.saturating_sub(1);
        let supported = self.support.is_some();
        if self.dodge.tick(
            input.dodge,
            supported && self.rolling == 0,
            s.grace,
            s.roll_recovery,
        ) {
            self.rolling = s.roll_ticks;
            self.roll_dir = if direction == Vec3::ZERO {
                forward(self.face + FRAC_PI_2)
            } else {
                direction
            };
            event = MotionEvent::Dodge;
        }
        self.gait.roll = (f32::from(self.rolling) / f32::from(s.roll_ticks) * PI)
            .sin()
            .max(0.);
        if self.rolling > 0 {
            let [base, peak] = s.roll_speed;
            delta = self.roll_dir * ((base + (peak - base) * self.gait.roll) / hz);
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
        self.gait.grounded = self.support.is_some();
        if self.gait.grounded || step.hit_ceiling {
            self.fall = 0.;
        }
        let travel = step.translation - carry;
        let distance = travel.x().hypot(travel.z());
        let speed = distance * hz;
        self.gait.weight = 0.;
        if self.gait.grounded && self.rolling == 0 && speed > 0.1 {
            self.gait.weight = (speed / s.walk).min(1.);
            let phase = self.gait.phase + distance * s.stride_radians_per_metre;
            if (self.gait.phase / PI) as u32 != (phase / PI) as u32 {
                event = MotionEvent::Footstep;
            }
            self.gait.phase = phase % TAU;
        }
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{math::Pose3, physics::BodyKind};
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
        driver.step(
            &world,
            &mut feet,
            MotionInput::default(),
            Some((support, drift)),
            |_| true,
        );
        assert!((feet.x() - 0.2).abs() < 0.005);
        assert_eq!(driver.gait().weight, 0.);
        let input = MotionInput {
            jump: true,
            ..Default::default()
        };
        driver.step(&world, &mut feet, input, Some((support, drift)), |_| true);
        assert!(feet.y() > 0.1 && (feet.x() - 0.2).abs() < 0.005);
        driver.reset();
        assert_eq!(driver.support(), None);
        assert!(!driver.gait().grounded);
    }
}
