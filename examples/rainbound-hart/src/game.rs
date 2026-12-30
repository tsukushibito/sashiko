//! One fixed update consumes one action in the window and in the route check.
use crate::{
    Result,
    combat::{Arrow, DRAW_TIME, Enemy, Hit, Kind, Motion},
    trail::{Chapter, Ground, Trail, flat, forward, heading, turn},
};
use sashiko::math::Vec3;
pub mod foot;
pub mod sight;

pub const HEARTS: u8 = 5;
pub const EVADE: u16 = 25;
pub const SWING: u16 = 28;
pub const MAX_FLIGHT: u16 = 102;
pub const BOW_COOLDOWN: u16 = 21;
pub const EYE_HEIGHT: f32 = 1.76;
const SHOULDER: f32 = 0.82;
const BOOM: f32 = 4.35;

#[derive(Default, Clone, Copy)]
pub struct Action {
    pub movement: [f32; 2],
    pub look: [f32; 2],
    pub sprint: bool,
    pub focus: bool,
    pub draw: bool,
    pub slash: bool,
    pub evade: bool,
    pub retry: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}

impl View {
    pub fn axes(self) -> [Vec3; 3] {
        let (v, h) = self.pitch.sin_cos();
        let f = forward(self.yaw);
        let right = f.cross(Vec3::Y);
        let dir = f * h + Vec3::Y * v;
        [right, right.cross(dir), dir]
    }
}

pub struct Hunter {
    pub feet: Vec3,
    pub facing: f32,
    pub hp: u8,
    pub gait: f32,
    pub speed: f32,
    pub travel: Vec3,
    pub draw: u16,
    pub release: u16,
    pub slash: u16,
    pub dodge: u16,
    pub hurt: u16,
    dash: Vec3,
    rest: u16,
}

impl Hunter {
    fn new(feet: Vec3, facing: f32) -> Self {
        Self {
            feet,
            facing,
            hp: HEARTS,
            gait: 0.,
            speed: 0.,
            travel: Vec3::ZERO,
            draw: 0,
            release: 0,
            slash: 0,
            dodge: 0,
            hurt: 0,
            dash: Vec3::ZERO,
            rest: 0,
        }
    }

    fn hurt(&mut self) {
        if self.hurt == 0 && self.dodge == 0 {
            self.hp = self.hp.saturating_sub(1);
            self.hurt = 78;
            self.draw = 0;
        }
    }

    fn walk(&mut self, ground: &impl Ground, action: Action, yaw: f32) {
        self.rest = self.rest.saturating_sub(1);
        self.hurt = self.hurt.saturating_sub(1);
        self.dodge = self.dodge.saturating_sub(1);
        self.slash = self.slash.saturating_sub(1);
        self.release = self.release.saturating_sub(1);
        let f = forward(yaw);
        let r = f.cross(Vec3::Y);
        let [x, z] = action.movement;
        let dir = (f * z + r * x).normalize_or_zero();
        if action.evade && self.rest == 0 {
            self.dash = if dir == Vec3::ZERO { r } else { dir };
            self.dodge = EVADE;
            self.rest = 46;
            self.draw = 0;
            self.slash = 0;
        }
        if action.slash && self.dodge == 0 && self.slash == 0 {
            self.slash = SWING;
            self.draw = 0;
        }
        let aimed =
            action.draw || self.draw > 0 || self.release > 0 || action.focus || self.slash > 0;
        if aimed || dir != Vec3::ZERO {
            self.facing = turn(self.facing, if aimed { yaw } else { heading(dir) }, 0.22);
        }
        let step = if self.dodge > 0 {
            self.dash * (10. * (self.dodge as f32 / EVADE as f32).sqrt())
        } else {
            let speed = if action.draw || self.slash > 0 {
                1.85
            } else if action.sprint {
                5.7
            } else {
                3.15
            };
            dir * speed
        };
        let next = ground.walk(self.feet, step / 60.);
        let distance = flat(next - self.feet).length();
        self.speed += (distance * 60. - self.speed) * 0.23;
        self.travel += (flat(next - self.feet).normalize_or_zero() - self.travel) * 0.32;
        self.gait += distance * self.stride_rate();
        self.feet = next;
    }

    pub fn stride_rate(&self) -> f32 {
        4.6 - 1.6 * ((self.speed - 3.15) / (5.7 - 3.15)).clamp(0., 1.)
    }
}

pub struct Game {
    pub trail: Trail,
    pub hunter: Hunter,
    pub foes: Vec<Enemy>,
    pub arrows: Vec<Arrow>,
    pub view: View,
    pub chapter: Chapter,
    pub near: usize,
    pub ticks: u64,
    pub elapsed: u64,
    pub feedback: Option<(Hit, Vec3, u16)>,
    pub focus: bool,
    pub cleansed: u8,
    pub kills: u8,
    checkpoint: Vec3,
    flee: usize,
    zoom: f32,
    // A contact shortens the arm immediately. Recover the lost distance
    // gradually when the trunk or wall leaves the line of sight.
    clearance: Option<f32>,
    brush: sight::Brush,
    pan: sight::Pan,
    watch_stag: bool,
}

impl Game {
    pub fn new(ground: &impl Ground) -> Result<Self> {
        let trail = Trail::read(ground)?;
        let feet = trail.start();
        let yaw = heading(trail.marks[0].direction);
        let mut game = Self {
            hunter: Hunter::new(feet, yaw),
            checkpoint: feet,
            view: View {
                eye: feet,
                yaw,
                pitch: -0.14,
            },
            zoom: 0.,
            clearance: None,
            brush: ground.brush(),
            pan: Default::default(),
            watch_stag: false,
            chapter: Chapter::Fields,
            near: 0,
            ticks: 0,
            elapsed: 0,
            feedback: None,
            foes: Vec::with_capacity(2),
            arrows: Vec::with_capacity(5),
            trail,
            focus: false,
            flee: 0,
            cleansed: 0,
            kills: 0,
        };
        game.spawn(ground)?;
        game.camera(ground, Action::default(), Vec3::ZERO);
        Ok(game)
    }

    fn spawn(&mut self, ground: &impl Ground) -> Result<()> {
        self.foes.clear();
        let p = self.trail.destination(self.chapter);
        let yaw = heading(self.hunter.feet - p);
        if let Some(kind) = self.chapter.enemy() {
            self.foes.push(Enemy::new(kind, p, yaw));
            if kind == Kind::Hound {
                let mut second = Enemy::new(kind, ground.stand([-31., 80.])?, yaw);
                second.time = 100;
                self.foes.push(second);
            }
        } else if self.chapter == Chapter::Chase {
            self.flee = self
                .near
                .saturating_sub(5)
                .max(self.trail.goal(Chapter::Chase));
            let mark = self.trail.marks[self.flee];
            let mut hart = Enemy::new(Kind::Hart, mark.feet, heading(-mark.direction));
            hart.motion = Motion::Flee;
            self.foes.push(hart);
        }
        Ok(())
    }

    pub fn target(&self) -> Option<&Enemy> {
        let p = self.hunter.feet;
        self.foes
            .iter()
            .filter(|e| {
                e.hp > 0 && e.motion != Motion::Flee && p.distance_squared(e.feet) < 28. * 28.
            })
            .min_by(|a, b| {
                p.distance_squared(a.feet)
                    .total_cmp(&p.distance_squared(b.feet))
            })
    }

    pub fn guide(&self) -> Vec3 {
        self.trail.guide(self.chapter, self.near, 4)
    }

    fn camera(&mut self, ground: &impl Ground, a: Action, travel: Vec3) {
        // Do not turn away from the ending just because F was still held
        // when the last arrow landed. A new look or focus takes over.
        if a.look != [0.; 2] || (a.focus && !self.focus) || self.elapsed >= 240 {
            self.watch_stag = false;
        }
        self.focus = a.focus;
        let center = self.hunter.feet + Vec3::Y * EYE_HEIGHT;
        let aim = self.target().map(Enemy::target);
        let zoom = if a.draw || self.hunter.draw > 0 {
            1.0
        } else if a.focus
            && let Some(hart) = self.foes.first().filter(|e| e.motion == Motion::Flee)
        {
            -sight::pursuit(hart.brow() - center, self.view.yaw)
        } else {
            0.0
        };
        self.zoom += (zoom - self.zoom).clamp(-1., 1.) * 0.13;
        let shoulder = SHOULDER - 0.17 * self.zoom;
        let boom = BOOM - 1.78 * self.zoom;
        let mut yaw = self.view.yaw + a.look[0];
        let mut pitch = self.view.pitch + a.look[1];
        if !a.focus || self.watch_stag {
            self.pan = Default::default();
        }
        if self.watch_stag {
            let d = self.foes[0].body() - center;
            yaw = turn(yaw, heading(d) - 0.22, 0.02);
            pitch = turn(pitch, -0.11, 0.011);
        } else if a.focus {
            let (target, rate) = if let Some(aim) = aim {
                let d = aim - center;
                let h = flat(d).length().max(0.01);
                let angle = (shoulder / h).min(0.68).asin();
                // The camera pivots above the grass. When sighting uphill it
                // stays at eye level, so include its setback in the pitch.
                let reach = h * angle.cos() + if d.y() > 0. { boom } else { 0. };
                ([heading(d) - angle, d.y().atan2(reach)], 0.068)
            } else {
                let d = self.guide() - self.hunter.feet;
                (
                    [heading(d), d.y().atan2(flat(d).length().max(1.)) - 0.18],
                    0.052,
                )
            };
            let [dx, dy] = self.pan.follow([yaw, pitch], target, rate);
            yaw += dx;
            pitch += dy;
        }
        pitch = pitch.clamp(-1.09, 0.93);
        let f = forward(yaw);
        let orbit = pitch.min(0.);
        let boom = boom + sight::downhill(self.zoom, orbit);
        let offset = f.cross(Vec3::Y) * shoulder - (f * orbit.cos() + Vec3::Y * orbit.sin()) * boom;
        let goal = center + offset;
        let stop = ground.boom(center, goal, sight::RADIUS);
        let release = self.clearance.map_or(f32::INFINITY, |r| r + 0.075);
        let limit = if stop == goal {
            release
        } else {
            release.min(((stop - center).length() - 0.04).max(0.))
        };
        let limit = limit.min(self.brush.limit(center, stop));
        let previous = self.clearance.unwrap_or(offset.length());
        let approach = sight::approach(ground, center, goal, travel, yaw - self.view.yaw);
        let limit = limit.min(approach.max(previous - 0.32));
        self.clearance = (limit < offset.length()).then_some(limit);
        let eye = self
            .clearance
            .map_or(goal, |r| center + offset.normalize_or_zero() * r);
        self.view = View { eye, yaw, pitch };
    }

    fn fire(&mut self, ground: &impl Ground) {
        let [right, _, dir] = self.view.axes();
        let tip = self.hunter.feet + Vec3::Y * 1.44 + right * 0.15;
        let eye = self.view.eye;
        let distance = self
            .target()
            .map_or(42., |e| (e.target() - eye).dot(dir).clamp(1., 55.));
        let ray = dir * distance;
        let point = ground.hit(eye, ray).unwrap_or(eye + ray);
        self.arrows
            .push(Arrow::fire(tip, point, self.hunter.draw, self.focus));
        self.hunter.release = BOW_COOLDOWN;
    }

    fn weapons(&mut self, ground: &impl Ground, action: Action) {
        if self.hunter.dodge == 0 && self.hunter.slash == 0 && self.hunter.release == 0 {
            if action.draw {
                self.hunter.draw = (self.hunter.draw + 1).min(DRAW_TIME);
            } else if self.hunter.draw > 0 {
                self.fire(ground);
                self.hunter.draw = 0;
            }
        }
        if self.hunter.slash == SWING - 9 {
            for enemy in &mut self.foes {
                let delta = enemy.body() - (self.hunter.feet + Vec3::Y);
                if enemy.hp != 0
                    && !matches!(enemy.kind, Kind::Hart | Kind::Straw)
                    && delta.length() < 2.5
                    && flat(delta).dot(forward(self.hunter.facing)) > -0.25
                    && ground.hit(self.hunter.feet + Vec3::Y, delta).is_none()
                {
                    let hit = enemy.strike(Hit::Wound, 2);
                    self.feedback = Some((hit, enemy.body(), hit.duration()));
                }
            }
        }
        for arrow in &mut self.arrows {
            if let Some(hit) = arrow.fly(ground, &mut self.foes) {
                if hit == Hit::Cleanse {
                    self.cleansed += 1;
                }
                self.feedback = Some((hit, arrow.tip, hit.duration()));
            }
        }
        self.arrows.retain(|arrow| arrow.age < MAX_FLIGHT);
    }

    fn stag(&mut self, ground: &impl Ground) {
        let hart = &mut self.foes[0];
        let d = self.hunter.feet - hart.feet;
        hart.moving = false;
        if self.chapter == Chapter::Rain {
            hart.flash = hart.flash.saturating_sub(1);
            if self.elapsed < 250 && d.length() > 3. {
                hart.yaw = turn(hart.yaw, heading(d), 0.055);
                hart.place(ground.walk(hart.feet, hart.forward() * 0.03));
            }
        } else if self.flee > self.trail.goal(Chapter::Hart)
            && (d.length() < 13. || self.flee >= self.near)
        {
            let next = self.trail.marks[self.flee - 1].feet;
            let step = next - hart.feet;
            if step.length() <= 0.115 {
                self.flee -= 1;
            }
            hart.yaw = turn(hart.yaw, heading(step), 0.17);
            hart.place(hart.feet + step.normalize_or_zero() * step.length().min(0.115));
        } else if self.chapter == Chapter::Hart && self.flee <= self.trail.goal(Chapter::Hart) {
            hart.motion = Motion::Idle;
        }
    }

    fn progress(&mut self, ground: &impl Ground) -> Result<()> {
        use Chapter::*;
        let p = self.hunter.feet;
        if self.chapter == Rain {
            return Ok(());
        }
        let goal = self.trail.destination(self.chapter);
        let reached = match self.chapter {
            Crossing | Chase => (goal - p).length() < 3. && (goal.y() - p.y()).abs() < 0.55,
            _ => self.foes.iter().all(|e| e.hp == 0),
        };
        if !reached {
            return Ok(());
        }
        if matches!(self.chapter, Hounds | Mud | Warrior) {
            self.kills += self.foes.len() as u8;
        }
        self.chapter = self.chapter.next();
        self.watch_stag = self.chapter == Rain;
        self.elapsed = 0;
        self.hunter.hp = HEARTS;
        self.arrows.clear();
        self.checkpoint = p;
        // The same stag crosses the deck and keeps running until the meadow.
        // Keep its position and stride across the two story transitions.
        if !matches!(self.chapter, Hart | Rain) {
            self.spawn(ground)?;
        }
        Ok(())
    }

    fn retry(&mut self, ground: &impl Ground) -> Result<()> {
        if self.chapter == Chapter::Rain {
            return Ok(());
        }
        self.near = self.trail.nearest(self.checkpoint);
        self.view.yaw = heading(self.guide() - self.checkpoint);
        self.view.pitch = -0.14;
        self.hunter = Hunter::new(self.checkpoint, self.view.yaw);
        self.arrows.clear();
        self.feedback = None;
        self.elapsed = 0;
        self.zoom = 0.;
        self.clearance = None;
        self.cleansed = 0;
        self.spawn(ground)?;
        self.camera(ground, Action::default(), Vec3::ZERO);
        Ok(())
    }

    pub fn step(&mut self, ground: &impl Ground, action: Action) -> Result<()> {
        if action.retry {
            return self.retry(ground);
        }
        if self.hunter.hp == 0 {
            return Ok(());
        }
        self.ticks += 1;
        self.elapsed += 1;
        if let Some((_, _, ttl)) = &mut self.feedback {
            *ttl -= 1;
            if *ttl == 0 {
                self.feedback = None;
            }
        }
        let previous = self.hunter.feet;
        self.hunter.walk(ground, action, self.view.yaw);
        self.near = self.trail.nearest(self.hunter.feet);
        if self.chapter == Chapter::Rain
            || self.foes.first().is_some_and(|e| e.motion == Motion::Flee)
        {
            self.stag(ground);
        } else {
            for e in &mut self.foes {
                if e.update(ground, self.hunter.feet) {
                    self.hunter.hurt();
                }
            }
        }
        self.camera(ground, action, self.hunter.feet - previous);
        if self.hunter.hp != 0 {
            self.weapons(ground, action);
            self.progress(ground)?;
        }
        Ok(())
    }
}
