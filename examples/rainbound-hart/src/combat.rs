//! Attacks are simulated at 60 Hz. Hit volumes and the visible curse use the
//! same actor pose. Neither the hunter's reticle nor a lock can grant a hit.
use crate::trail::{Ground, flat, forward, heading, turn};
use sashiko::math::Vec3;

pub const HART_CURSES: u8 = 3;
pub const WARRIOR_HP: u8 = 5;
pub const DRAW_TIME: u16 = 42;
pub const GRAVITY: f32 = 9.81;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Straw,
    Hound,
    Mud,
    Warrior,
    Hart,
}

use Kind::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Idle,
    Approach,
    Windup,
    Charge,
    Recover,
    Flee,
    Peace,
}
use Motion::*;

#[derive(Clone, Copy, Debug)]
pub struct Enemy {
    pub kind: Kind,
    pub feet: Vec3,
    pub yaw: f32,
    pub gait: f32,
    pub moving: bool,
    pub hp: u8,
    pub motion: Motion,
    pub time: u16,
    pub flash: u16,
    struck: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Wound,
    Guard,
    Body,
    Sealed,
    Cleanse,
}

impl Hit {
    pub fn duration(self) -> u16 {
        match self {
            Hit::Cleanse => 74,
            Hit::Wound => 32,
            _ => 44,
        }
    }
}

impl Enemy {
    pub fn new(kind: Kind, feet: Vec3, yaw: f32) -> Self {
        Self {
            kind,
            feet,
            yaw,
            motion: Idle,
            time: 0,
            gait: 0.,
            moving: false,
            struck: false,
            flash: 0,
            hp: match kind {
                Straw => 1,
                Hound => 2,
                Mud => 4,
                Warrior => WARRIOR_HP,
                Hart => HART_CURSES,
            },
        }
    }

    pub fn place(&mut self, feet: Vec3) {
        let stride = flat(feet - self.feet).length();
        self.moving = stride > 0.;
        self.gait += stride * if self.kind == Hart { 2.3 } else { 3.8 };
        self.feet = feet;
    }

    pub fn forward(&self) -> Vec3 {
        forward(self.yaw)
    }

    pub fn body(&self) -> Vec3 {
        let h = match self.kind {
            Hound => 0.57,
            Mud => 1.08,
            Warrior => 1.03,
            Straw => 1.22,
            Hart => 1.32,
        };
        self.feet + Vec3::Y * h
    }

    /// The hart lowers its brow to charge and raises it during the opening.
    pub fn brow(&self) -> Vec3 {
        let (height, reach) = match self.motion {
            Windup | Charge => (1.51, 1.45),
            Recover => (2.46, 1.02),
            Peace => (1.86, 1.30),
            _ => (2.16, 1.14),
        };
        self.feet + Vec3::Y * height + self.forward() * reach
    }

    pub fn curse(&self, slot: u8) -> Vec3 {
        let side = self.forward().cross(Vec3::Y);
        let (x, y) = match slot {
            1 => (0., 0.90),
            2 => (0.62, 0.76),
            _ => (-0.62, 0.76),
        };
        self.brow() + side * x + Vec3::Y * y - self.forward() * 0.24
    }

    pub fn target(&self) -> Vec3 {
        if self.kind == Hart && self.motion == Recover {
            self.curse(self.hp)
        } else {
            self.body()
        }
    }

    fn start(&mut self, motion: Motion, ticks: u16) {
        self.motion = motion;
        self.time = ticks;
        self.struck = false;
    }

    /// The last part of the windup commits to a line. No homing during a rush.
    pub fn update(&mut self, ground: &impl Ground, player: Vec3) -> bool {
        self.moving = false;
        self.flash = self.flash.saturating_sub(1);
        if self.hp == 0 || self.kind == Straw {
            return false;
        }
        let delta = flat(player - self.feet);
        let distance = delta.length();
        let bearing = heading(delta);
        if self.motion == Idle && distance >= 19. {
            return false;
        }
        self.time = self.time.saturating_sub(1);
        // range, walk speed, tell, lunge speed, duration, recovery, contact
        let (range, pace, tell, speed, rush, opening, reach) = match self.kind {
            Hound => (4.8, 3.85, 33, 10., 33, 57, 1.15),
            Mud => (3.1, 2.25, 67, 4., 30, 100, 1.92),
            Warrior => (5., 3.4, 42, 7.6, 37, 76, 1.9),
            Hart => (16., 4.1, 78, 13.5, 85, 204, 1.74),
            Straw => unreachable!(),
        };
        let mut damage = false;
        match self.motion {
            Idle if self.time == 0 => self.start(Approach, 0),
            Approach => {
                self.yaw = turn(self.yaw, bearing, 0.13);
                if distance <= range && self.forward().dot(delta) >= 0.91 * distance {
                    self.start(Windup, tell);
                } else {
                    self.place(ground.walk(self.feet, delta.normalize_or_zero() * (pace / 60.)));
                }
            }
            Windup => {
                if self.time > 24 {
                    self.yaw = turn(self.yaw, bearing, 0.11);
                }
                if self.time == 0 {
                    self.start(Charge, rush);
                }
            }
            Charge => {
                self.place(ground.walk(self.feet, self.forward() * (speed / 60.)));
                let gap = player - self.feet;
                if !self.struck
                    && flat(gap).length() < reach
                    && gap.y().abs() < 1.5
                    && self.forward().dot(gap) >= -0.6
                {
                    self.struck = true;
                    damage = true;
                }
                if self.time == 0 {
                    self.start(Recover, opening);
                }
            }
            Recover => {
                if self.kind == Hart && self.time > 160 {
                    self.yaw = turn(self.yaw, bearing, 0.14);
                }
                if self.time == 0 {
                    self.start(Approach, 0);
                }
            }
            _ => {}
        }
        damage
    }

    /// First contact along an arrow segment, before the nearest fixed obstacle.
    pub fn intercept(&self, start: Vec3, step: Vec3) -> Option<(f32, Hit)> {
        if self.hp == 0 || matches!(self.motion, Flee | Peace) {
            return None;
        }
        let mut closest = None;
        let mut test = |center, radius, hit| {
            if let Some(t) = sphere(start, step, center, radius)
                && closest.is_none_or(|(near, _)| t < near)
            {
                closest = Some((t, hit));
            }
        };
        if self.kind == Hart {
            for i in 1..=self.hp {
                test(
                    self.curse(i),
                    0.37,
                    if self.motion == Recover && i == self.hp {
                        Hit::Cleanse
                    } else {
                        Hit::Sealed
                    },
                );
            }
            for d in [-0.62, 0., 0.62] {
                test(self.body() + self.forward() * d, 0.65, Hit::Body);
            }
            test(self.brow(), 0.41, Hit::Body);
        } else {
            let r = match self.kind {
                Straw => 0.71,
                Hound => 0.54,
                Mud => 0.79,
                _ => 0.53,
            };
            test(self.body(), r, Hit::Wound);
            if self.kind != Straw {
                test(
                    self.body()
                        + if self.kind == Hound {
                            self.forward() * 0.58
                        } else {
                            Vec3::Y * 0.59
                        },
                    r * 0.76,
                    Hit::Wound,
                );
            }
        }
        closest
    }

    pub fn strike(&mut self, hit: Hit, power: u8) -> Hit {
        match hit {
            Hit::Cleanse if self.kind == Hart && self.motion == Recover && self.hp != 0 => {
                self.hp -= 1;
                self.flash = 20;
                self.start(if self.hp == 0 { Peace } else { Idle }, 46);
            }
            Hit::Wound if self.kind == Warrior && !matches!(self.motion, Windup | Recover) => {
                return Hit::Guard;
            }
            Hit::Wound if self.kind != Hart => {
                self.hp = self.hp.saturating_sub(power);
                self.flash = 10;
            }
            _ => {}
        }
        hit
    }
}

fn sphere(origin: Vec3, delta: Vec3, center: Vec3, radius: f32) -> Option<f32> {
    let v = center - origin;
    let c = v.dot(v) - radius * radius;
    if c <= 0. {
        return Some(0.);
    }
    let a = delta.dot(delta);
    let b = v.dot(delta);
    let disc = b * b - a * c;
    if b <= 0. || disc < 0. {
        return None;
    }
    let t = c / (b + disc.sqrt());
    (t <= 1.).then_some(t)
}

#[derive(Clone, Copy, Debug)]
pub struct Arrow {
    pub tip: Vec3,
    pub velocity: Vec3,
    pub power: u8,
    pub age: u16,
}

impl Arrow {
    pub fn fire(tip: Vec3, point: Vec3, draw: u16, assist: bool) -> Self {
        let tension = (draw as f32 / DRAW_TIME as f32).min(1.);
        let speed = 25. + 27. * tension;
        let d = point - tip;
        let drop = if assist {
            0.5 * GRAVITY * d.dot(d) / (speed * speed)
        } else {
            0.
        };
        Self {
            tip,
            velocity: (d + Vec3::Y * drop).normalize_or_zero() * speed,
            power: if tension >= 0.80 { 2 } else { 1 },
            age: 0,
        }
    }

    pub fn fly(&mut self, ground: &impl Ground, foes: &mut [Enemy]) -> Option<Hit> {
        let step = (self.velocity - Vec3::Y * (GRAVITY / 120.)) / 60.;
        let obstacle = ground.hit(self.tip, step);
        let mut nearest = obstacle.map_or(1.01, |p| (p - self.tip).length() / step.length());
        let mut contact = None;
        for enemy in foes {
            if let Some((t, hit)) = enemy.intercept(self.tip, step)
                && t < nearest
            {
                nearest = t;
                contact = Some((enemy, hit));
            }
        }
        self.age += 1;
        self.tip += step * nearest.min(1.);
        self.velocity = self.velocity - Vec3::Y * (GRAVITY / 60.);
        if let Some((enemy, hit)) = contact {
            self.age = u16::MAX;
            return Some(enemy.strike(hit, self.power));
        }
        if obstacle.is_some() {
            self.age = u16::MAX;
        }
        None
    }
}
