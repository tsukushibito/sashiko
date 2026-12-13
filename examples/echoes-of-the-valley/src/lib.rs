//! Echoes of the Valley. The window and replay drive this same 60 Hz world.
pub mod route;
mod sentinel;
pub mod valley;

use sashiko::{
    math::Vec3,
    physics::{Bodies, CapsuleMotor},
    save::SaveData,
    space::{OrbitCamera, OrbitView},
};
pub use sentinel::{Phase, Sentinel};
use serde::{Deserialize, Serialize};
use valley::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub walk: [f32; 2],
    pub look: [f32; 2],
    pub run: bool,
    pub jump: bool,
    pub dodge: bool,
    pub echo: bool,
    pub use_item: bool,
    pub guide: bool,
    pub lock: bool,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub blooms: u8,
    pub bridge: bool,
    pub canyon: bool,
    pub seals: u8,
    pub relic: bool,
    pub returned: bool,
    pub won: bool,
    pub checkpoint: u8,
}
impl Progress {
    pub fn unlocked(self) -> bool {
        self.blooms == 7 && self.canyon
    }
    fn spawn(self) -> Site {
        match self.checkpoint {
            1..=3 => {
                let [x, z] = BLOOMS[self.checkpoint as usize - 1];
                [x, z + 4.]
            }
            4 => [160., 27.],
            5 => [160., -10.],
            6 => [0., -150.],
            7 => [0., -183.],
            8 => [40., -66.],
            _ => CAMP,
        }
    }
}
impl SaveData for Progress {
    const VERSION: u32 = 1;
    fn validate(&self) -> std::io::Result<()> {
        let checkpoint_ok = match self.checkpoint {
            0 => self.blooms == 0 && !self.bridge,
            1..=3 => self.blooms & (1 << (self.checkpoint - 1)) != 0,
            4 => self.bridge,
            5 => self.canyon,
            6 => self.unlocked(),
            7 => self.relic,
            8 => self.returned,
            _ => false,
        };
        if !checkpoint_ok
            || self.blooms > 7
            || self.seals > 3
            || self.canyon && !self.bridge
            || self.seals > 0 && !self.unlocked()
            || self.relic && self.seals != 3
            || self.returned && !self.relic
            || self.won && !self.returned
        {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Sound {
    #[default]
    Quiet,
    Step,
    Echo,
    Note(usize),
    Success,
    Warning,
    Hurt,
    Dodge,
    Miss,
    Finale,
}

pub struct Game {
    pub world: Valley,
    pub progress: Progress,
    pub player: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub face: f32,
    pub sentinel: Sentinel,
    pub locked: bool,
    pub hp: u8,
    pub clock: u64,
    pub stride: f32,
    pub speed: f32,
    pub grounded: bool,
    pub rolling: u8,
    pub pulse: u8,
    pub note: usize,
    pub tune: u16,
    pub dead: u8,
    pub message: &'static str,
    pub timeout: u16,
    pub sound: Sound,
    pub view: OrbitView,
    pub lifted: bool,
    pub lift_time: u64,
    pub beacon: u16,
    camera: OrbitCamera,
    motor: CapsuleMotor,
    fall: f32,
    cooldown: u8,
    roll_dir: Vec3,
    on_platform: bool,
    in_pass: bool,
}
pub fn dir(yaw: f32) -> Vec3 {
    Vec3::new(yaw.sin(), 0., -yaw.cos())
}
pub fn angle(d: Vec3) -> f32 {
    d.x().atan2(-d.z())
}
pub fn wrap(a: f32) -> f32 {
    a.sin().atan2(a.cos())
}

impl Game {
    pub fn new(progress: Progress) -> Self {
        let player = at(progress.spawn()) + Vec3::Y * 0.15;
        let mut world = Valley::new();
        if progress.relic {
            world.open_pass();
        }
        world.update(player, 0);
        let yaw = if progress.relic {
            std::f32::consts::PI
        } else {
            0.
        };
        let pitch: f32 = 0.20;
        Self {
            world,
            progress,
            player,
            yaw,
            pitch,
            face: yaw,
            sentinel: Sentinel::new(),
            locked: false,
            hp: 4,
            clock: 0,
            stride: 0.,
            speed: 0.,
            grounded: false,
            rolling: 0,
            pulse: 0,
            note: 0,
            tune: 0,
            dead: 0,
            message: if progress == Progress::default() {
                "二つの花道　どちらの遺跡からでも巡れる"
            } else {
                "調査記録から旅を再開した"
            },
            timeout: 280,
            sound: Sound::Quiet,
            view: OrbitView {
                eye: player + Vec3::Y * 2.7 - dir(yaw) * 4.6,
                forward: dir(yaw) * pitch.cos() - Vec3::Y * pitch.sin(),
            },
            lifted: false,
            lift_time: 0,
            beacon: 310,
            camera: OrbitCamera::new(4.8, 0.25).unwrap(),
            motor: CapsuleMotor::new(0.32, 1.78, 0.38, 0.85, 0.36).unwrap(),
            fall: 0.,
            cooldown: 0,
            roll_dir: Vec3::ZERO,
            on_platform: false,
            in_pass: false,
        }
    }
    pub fn camera_at_title(&self) -> OrbitView {
        let eye = self.player + Vec3::new(-2.2, 1.6, 4.0);
        OrbitView {
            eye,
            forward: Vec3::new(0.06, -0.073, -1.).normalize_or_zero(),
        }
    }
    pub fn tell(&mut self, s: &'static str, sound: Sound) {
        self.message = s;
        self.timeout = 160;
        self.sound = sound;
    }
    pub fn goal(&self) -> (Site, &'static str) {
        let a = self.progress;
        if a.won {
            return (CAMP, "谷の記録を持ち帰った");
        }
        if a.returned {
            return (CAMP, "調査キャンプへ帰還する");
        }
        if a.relic {
            return if self.in_pass {
                (RETURN, "洞窟を抜けて谷へ戻る")
            } else {
                (PASS, "光る門から帰還洞窟へ")
            };
        }
        if a.seals == 3 {
            return (RELIC, "祭壇で遺物を受け取る");
        }
        if a.unlocked() && self.player.x() > 25. && self.player.z() > -66. {
            return ([0., -38.], "谷の中央を通って大神殿へ");
        }
        if a.unlocked() {
            return (ARENA, "大神殿で守護者の封印を解く");
        }
        let flower = BLOOMS
            .iter()
            .enumerate()
            .filter(|(i, _)| a.blooms & (1 << i) == 0)
            .min_by(|(_, x), (_, y)| dist(self.player, **x).total_cmp(&dist(self.player, **y)))
            .map(|(_, p)| *p);
        if let Some(f) = flower
            && (a.canyon || dist(self.player, f) < dist(self.player, BELLS[1]))
        {
            return (f, "花の遺跡で三つの紋章を探す");
        }
        if !a.bridge {
            return (BELLS[1], "渓谷で五つの音を再現する");
        }
        if self.lifted {
            (ALTAR, "対岸の石碑を調べる")
        } else {
            ([160., 21.], "動く石の舟で渓谷を渡る")
        }
    }
    fn movement(&mut self, i: Input) {
        let forward = dir(self.yaw);
        let motion = forward * i.walk[1] + Vec3::new(-forward.z(), 0., forward.x()) * i.walk[0];
        let direction = motion.normalize_or_zero();
        let mut delta = direction * (motion.length().min(1.) * if i.run { 6.2 } else { 3.3 } / 60.);
        if i.dodge && self.cooldown == 0 && self.grounded {
            self.rolling = 24;
            self.cooldown = 42;
            self.roll_dir = if direction == Vec3::ZERO {
                dir(self.face + std::f32::consts::FRAC_PI_2)
            } else {
                direction
            };
            self.sound = Sound::Dodge;
        }
        if self.rolling > 0 {
            let u = (24 - self.rolling) as f32 / 24.;
            delta = self.roll_dir * (0.075 + 0.12 * (u * std::f32::consts::PI).sin());
        }
        if self.locked {
            self.face = angle(self.sentinel.pos - self.player)
        } else if delta != Vec3::ZERO {
            self.face += wrap(angle(delta) - self.face) * 0.28;
        }
        if i.jump && self.grounded && self.rolling == 0 {
            self.fall = 7.;
        }
        self.fall = (self.fall - 19. / 60.).max(-24.);
        if self.progress.bridge && dist(self.player, [160., 10.]) < 56. {
            let old = platform(self.lift_time);
            self.lift_time += 1;
            let new = platform(self.lift_time);
            if old != new || self.lift_time == 1 {
                self.world
                    .physics
                    .set_translation(self.world.lift.0, new)
                    .unwrap();
                self.world.physics.synchronize();
                if self.on_platform && self.fall <= 0. {
                    delta = delta + new - old;
                }
            }
        }
        let before = self.player;
        let wish = before + delta;
        if wish.x().abs() > 245. || wish.z().abs() > 245. || !self.world.ready(wish) {
            delta = Vec3::ZERO;
        }
        let step = self.motor.resolve(
            &self.world.physics,
            before,
            delta + Vec3::Y * (self.fall / 60.),
            Bodies::Fixed,
        );
        self.player = before + step.translation;
        self.grounded = step.ground.is_some();
        self.on_platform = step.ground.is_some_and(|g| g.collider == self.world.lift.1);
        if self.on_platform && self.lift_time > 0 && self.player.z() < 9. {
            self.lifted = true;
        }
        if self.grounded || step.hit_ceiling {
            self.fall = 0.;
        }
        let last = self.stride;
        self.speed = step.translation.x().hypot(step.translation.z()) * 60.;
        if self.grounded && self.rolling == 0 && self.speed > 0.1 {
            self.stride += self.speed / 60. * 2.7;
            if (last / std::f32::consts::PI) as u32 != (self.stride / std::f32::consts::PI) as u32 {
                self.sound = Sound::Step;
            }
        }
        if self.player.y() < -3. && dist(self.player, [160., 10.]) < 23. {
            self.player = at([160., 24.]) + Vec3::Y * 0.25;
            self.fall = 0.;
            self.lifted = false;
            self.tell("渓谷に落ちた　石の舟を待とう", Sound::Miss);
        }
    }
    pub fn near(&self, p: Site, r: f32) -> bool {
        dist(self.player, p) < r
    }
    fn resonate(&mut self) {
        self.pulse = 60;
        self.sound = Sound::Echo;
        for (j, p) in BLOOMS.into_iter().enumerate() {
            if self.progress.blooms & (1 << j) == 0 && self.near(p, 14.) {
                self.tell("紋章が浮かんだ　光が消える前に調べる", Sound::Note(j));
                return;
            }
        }
        if self.near(BELLS[1], 24.) && !self.progress.bridge {
            self.tune = 180;
            self.note = 0;
            self.tell("響きを覚え、同じ順で石を調べる", Sound::Note(MELODY[0]));
        } else if self.progress.unlocked() && self.progress.seals < 3 && self.near(ARENA, 40.) {
            if self.sentinel.phase == Phase::Exposed
                && (self.sentinel.pos - self.player).length() < 6.5
            {
                self.progress.seals += 1;
                self.sentinel.recover();
                self.locked = self.progress.seals != 3;
                self.tell(
                    if self.progress.seals == 3 {
                        "最後の封印が解けた"
                    } else {
                        "封印を一つ解いた"
                    },
                    Sound::Success,
                );
            } else {
                self.sentinel.alert = true;
                self.tell("赤い閃光で回避　青い隙に近くで共鳴", Sound::Warning);
            }
        }
    }
    fn interact(&mut self) {
        for (j, p) in BLOOMS.into_iter().enumerate() {
            if self.near(p, 3.8) && self.progress.blooms & (1 << j) == 0 {
                if self.pulse > 0 {
                    self.progress.blooms |= 1 << j;
                    self.progress.checkpoint = j as u8 + 1;
                    self.tell("花の紋章を記録した", Sound::Success);
                } else {
                    self.tell("近くで共鳴し、紋章を見つけよう", Sound::Quiet);
                }
                return;
            }
        }
        if !self.progress.bridge && self.tune == 0 {
            for (j, p) in BELLS.into_iter().enumerate() {
                if self.near(p, 3.8) {
                    if j == MELODY[self.note] {
                        self.note += 1;
                        self.sound = Sound::Note(j);
                        if self.note == MELODY.len() {
                            self.progress.bridge = true;
                            self.progress.checkpoint = 4;
                            self.tell("石の舟が動き出した", Sound::Success);
                        }
                    } else {
                        self.note = 0;
                        self.tell("響きが違う　共鳴で旋律を聴き直せる", Sound::Miss);
                    }
                    return;
                }
            }
        }
        if self.near(ALTAR, 4.) && !self.progress.canyon {
            if self.lifted {
                self.progress.canyon = true;
                self.progress.checkpoint = 5;
                self.tell("渓谷の紋章を記録した", Sound::Success);
            } else {
                self.tell("南岸の石の舟に乗ってここへ来よう", Sound::Miss);
            }
        } else if self.near(RELIC, 4.) && !self.progress.relic {
            if self.progress.seals == 3 {
                self.progress.relic = true;
                self.progress.checkpoint = 7;
                self.locked = false;
                self.world.open_pass();
                self.tell("遺物を手にした　東の洞窟が開いた", Sound::Success);
            } else {
                self.tell("祭壇はまだ封印されている", Sound::Miss);
            }
        } else if self.near(CAMP, 5.) && self.progress.returned {
            self.progress.won = true;
            self.tell("谷の記録を持ち帰った", Sound::Finale);
        }
    }
    /// Returns false while streaming the spawn floor. The host retains this input.
    pub fn tick(&mut self, i: Input) -> bool {
        self.sound = Sound::Quiet;
        self.world.update(self.player, self.clock);
        if !self.world.ready(self.player) {
            return false;
        }
        if self.progress.won || self.dead > 0 {
            return true;
        }
        self.clock += 1;
        self.rolling = self.rolling.saturating_sub(1);
        self.cooldown = self.cooldown.saturating_sub(1);
        self.timeout = self.timeout.saturating_sub(1);
        self.pulse = self.pulse.saturating_sub(1);
        self.beacon = if i.guide {
            160
        } else {
            self.beacon.saturating_sub(1)
        };
        if self.tune > 0 {
            self.tune -= 1;
            if self.tune > 0 && self.tune.is_multiple_of(36) {
                self.sound = Sound::Note(MELODY[5 - self.tune as usize / 36]);
            }
        }
        let arena = self.progress.unlocked() && self.progress.seals < 3 && self.near(ARENA, 34.);
        if !arena {
            self.locked = false;
        } else if i.lock {
            self.locked = !self.locked;
        }
        if self.locked {
            self.yaw += wrap(angle(self.sentinel.pos - self.player) - self.yaw) * 0.18;
        } else {
            self.yaw = wrap(self.yaw + i.look[0]);
        }
        self.pitch = (self.pitch + i.look[1]).clamp(-0.55, 1.06);
        self.movement(i);
        if self.progress.unlocked() && self.progress.seals < 3 && self.near(ARENA, 28.) {
            if self.progress.checkpoint != 6 {
                self.progress.checkpoint = 6;
                self.tell("赤い閃光で回避　青い隙に近くで共鳴", Sound::Warning);
            }
            let hit = self.sentinel.tick(self.player, self.rolling, &self.world);
            if hit {
                self.hp -= 1;
                self.tell("衝撃を受けた", Sound::Hurt);
                if self.hp == 0 {
                    self.dead = 1;
                }
            } else if self.sentinel.phase == Phase::Windup && self.sentinel.ticks == 1 {
                self.sound = Sound::Warning;
            }
        }
        if self.dead == 0 {
            if i.echo && self.pulse <= 40 && self.rolling < 10 {
                self.resonate();
            }
            if i.use_item {
                self.interact();
            }
            if self.progress.relic && self.near(PASS, 5.) {
                self.in_pass = true;
            }
            if self.in_pass && !self.progress.returned && self.near(RETURN, 7.) {
                self.progress.returned = true;
                self.progress.checkpoint = 8;
                self.tell("谷を抜けた　記録を持ち帰ろう", Sound::Success);
            }
        }
        // Pan up smoothly on approach so the giant's telegraph stays visible.
        let framing = if arena {
            ((18. - (self.sentinel.pos - self.player).length()) / 13.).clamp(0., 1.)
        } else {
            0.
        };
        self.view = self
            .camera
            .follow(
                &self.world.physics,
                self.player + Vec3::Y * (1.45 + 0.48 * framing),
                self.yaw,
                self.pitch - 0.17 * framing,
                0.12,
            )
            .unwrap();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advance(g: &mut Game, input: Input) {
        while !g.tick(input) {
            std::thread::yield_now()
        }
    }

    #[test]
    fn failed_sequence_and_premature_shrine_do_not_award_progress() {
        let mut game = Game::new(Progress::default());
        game.player = at(BELLS[1]);
        let inspect = Input {
            use_item: true,
            ..Default::default()
        };
        advance(&mut game, inspect);
        assert_eq!(game.note, 1);
        advance(&mut game, inspect);
        assert_eq!(game.note, 0);
        assert!(!game.progress.bridge);
        game.player = at(ALTAR);
        advance(&mut game, inspect);
        assert!(!game.progress.canyon);
        game.player = at(RELIC);
        advance(&mut game, inspect);
        assert!(!game.progress.relic);
    }

    #[test]
    fn death_restores_checkpoint_and_completed_seals() {
        let data = Progress {
            blooms: 7,
            bridge: true,
            canyon: true,
            seals: 1,
            checkpoint: 6,
            ..Default::default()
        };
        let mut g = Game::new(data);
        g.player = at(ARENA);
        for _ in 0..1400 {
            advance(&mut g, Input::default());
            if g.dead != 0 {
                break;
            }
        }
        assert_eq!(g.hp, 0);
        let again = Game::new(g.progress);
        assert!(again.hp > 0 && again.dead == 0 && again.progress == data);
        assert!(again.near(data.spawn(), 0.1));
        assert!(
            Progress {
                checkpoint: 8,
                ..data
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn relic_requires_the_return_pass_before_camp() {
        let mut g = Game::new(Progress {
            blooms: 7,
            bridge: true,
            canyon: true,
            seals: 3,
            relic: true,
            checkpoint: 7,
            ..Default::default()
        });
        g.player = at(RETURN);
        advance(&mut g, Input::default());
        assert!(!g.progress.returned);
        g.player = at(PASS);
        advance(&mut g, Input::default());
        g.player = at(RETURN);
        advance(&mut g, Input::default());
        assert!(g.progress.returned && !g.progress.won);
    }
}
