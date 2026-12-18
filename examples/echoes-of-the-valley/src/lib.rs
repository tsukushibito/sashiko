//! Echoes of the Valley. The window and replay drive this same 60 Hz world.
mod app;
#[cfg(any(all(windows, feature = "desktop"), feature = "audio-review"))]
mod audio;
pub use app::run;
#[cfg(any(feature = "qa", all(windows, feature = "desktop")))]
mod controls;
#[cfg(all(windows, feature = "desktop"))]
mod desktop;
#[cfg(any(test, feature = "qa", all(windows, feature = "desktop")))]
mod journey;
#[cfg(any(feature = "qa", all(windows, feature = "desktop")))]
mod menu;
#[cfg(feature = "qa")]
mod qa;
#[cfg(feature = "review-cli")]
pub mod review;
mod tour;
pub mod weather;

fn install_world(
    game: &mut crate::Game,
    root: &std::path::Path,
) -> Result<sashiko::asset::Digest, Box<dyn std::error::Error>> {
    let (revision, layout) = crate::valley::world::open(root)?;
    game.world.set_layout(layout)?;
    eprintln!("world {revision}");
    Ok(revision)
}

pub mod route;
mod sentinel;
pub mod streaming;
mod traveller;
pub use traveller::Traveller;
pub mod valley;

use sashiko::{
    gameplay::{ActionWindow, Objectives, nearest},
    math::Vec3,
    physics::{Bodies, CapsuleMotor, PhysicsWorld},
    save::SaveData,
    space::{MotionInput, MotionSettings, MotionStep, OrbitCamera, OrbitView, ThirdPerson},
};
pub use sentinel::{Phase, Sentinel};
use serde::{Deserialize, Serialize};
use valley::*;

const SENTINEL_RADIUS: f32 = 28.;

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
    pub blooms: Objectives<3>,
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
        self.blooms.complete() && self.canyon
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
            0 => self.blooms.is_empty() && !self.bridge,
            1..=3 => self.blooms.contains(usize::from(self.checkpoint - 1)),
            4 => self.bridge,
            5 => self.canyon,
            6 => self.unlocked(),
            7 => self.relic,
            8 => self.returned,
            _ => false,
        };
        if !checkpoint_ok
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interaction {
    Bloom(usize),
    Bell(usize),
    Altar,
    Relic,
    Camp,
}
impl Interaction {
    pub fn hint(self) -> &'static str {
        match self {
            Self::Bloom(_) => "花の紋章を調べる",
            Self::Bell(_) => "石を鳴らす",
            Self::Altar => "渓谷の紋章を調べる",
            Self::Relic => "祭壇を調べる",
            Self::Camp => "調査記録を提出する",
        }
    }
}

pub struct Game {
    pub weather: weather::ValleyWeather,
    pub world: Valley,
    pub progress: Progress,
    pub player: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub motion: ThirdPerson,
    pub traveller: Traveller,
    pub sentinel: Sentinel,
    pub locked: bool,
    pub hp: u8,
    pub clock: u64,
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
    echo: ActionWindow,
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

/// Keep the player in frame when the orbit arm retracts against a wall.
/// Lift only through clear space. The virtual aiming point moves a little
/// ahead so looking straight down never reverses the horizontal basis.
fn frame_traveller(world: &PhysicsWorld, pivot: Vec3, mut view: OrbitView) -> OrbitView {
    let distance = (view.eye - pivot).length();
    if distance >= 3. {
        return view;
    }
    let t = 1. - distance / 3.;
    let rise = 2.45 * t * t * (3. - 2. * t);
    let fraction = world
        .sweep_ball(view.eye, 0.2, Vec3::Y * rise, Bodies::All)
        .map_or(1., |hit| hit.fraction.clamp(0., 1.));
    let lifted = fraction * rise;
    if lifted > 0. {
        let ahead = Vec3::new(view.forward.x(), 0., view.forward.z()).normalize_or_zero();
        view.eye += Vec3::Y * lifted;
        view.forward = (pivot - view.eye + ahead * (0.12 * lifted)).normalize_or_zero();
    }
    view
}

impl Game {
    pub fn environment(&self) -> sashiko::environment::Snapshot {
        self.weather.at(self.clock)
    }

    pub fn new(progress: Progress) -> Self {
        Self::with_streams(progress, streaming::Streams::new())
    }

    pub fn with_streams(progress: Progress, streams: streaming::Streams) -> Self {
        Self::with_weather(progress, streams, weather::Playback::default())
    }

    fn with_weather(
        progress: Progress,
        streams: streaming::Streams,
        plan: weather::Playback,
    ) -> Self {
        let player = at(progress.spawn()) + Vec3::Y * 0.15;
        let mut world = Valley::with_streams(streams);
        if progress.relic {
            world.open_pass();
        }
        // Only queue work here. Install after any stored layout has been restored.
        world.prefetch(player);
        let yaw = if progress.relic {
            std::f32::consts::PI
        } else {
            0.
        };
        let pitch: f32 = 0.20;
        Self {
            weather: weather::ValleyWeather::new(plan),
            world,
            progress,
            player,
            yaw,
            pitch,
            motion: ThirdPerson::new(
                CapsuleMotor::new(0.32, 1.78, 0.38, 0.85, 0.36).unwrap(),
                yaw,
                MotionSettings::default(),
                Traveller::roll(),
            )
            .unwrap(),
            traveller: Traveller::new(yaw),
            sentinel: Sentinel::new(),
            locked: false,
            hp: 4,
            clock: 0,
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
            echo: ActionWindow::default(),
            in_pass: false,
        }
    }
    pub fn frame_title(&mut self) {
        self.traveller.preview();
        self.view = OrbitView {
            eye: self.player + Vec3::new(-1.42, 1.34, 2.81),
            forward: Vec3::new(0.02, -0.138, -1.).normalize_or_zero(),
        };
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
            .filter(|(i, _)| !a.blooms.contains(*i))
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
    fn movement(&mut self, i: Input) -> MotionStep {
        let mut platform_delta = None;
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
                platform_delta = Some((self.world.lift.1, new - old));
            }
        }
        let intent = MotionInput {
            axes: i.walk,
            camera_yaw: self.yaw,
            look_at: self.locked.then_some(self.sentinel.pos),
            sprint: i.run,
            jump: i.jump,
            dodge: i.dodge,
            ..Default::default()
        };
        let intent = self
            .traveller
            .balance(&self.world.physics, self.player, &self.motion, intent);
        let resolved = self.motion.step(
            &self.world.physics,
            &mut self.player,
            intent,
            platform_delta,
            |wish| wish.x().abs() <= 245. && wish.z().abs() <= 245. && self.world.ready(wish),
        );
        if resolved.started_dodge {
            self.sound = Sound::Dodge;
        }
        if self.motion.support() == Some(self.world.lift.1)
            && self.lift_time > 0
            && self.player.z() < 9.
        {
            self.lifted = true;
        }
        if self.player.y() < -3. && dist(self.player, [160., 10.]) < 23. {
            self.player = at([160., 24.]) + Vec3::Y * 0.25;
            self.motion.reset();
            self.traveller.reset(self.motion.facing());
            self.lifted = false;
            self.tell("渓谷に落ちた　石の舟を待とう", Sound::Miss);
            return MotionStep::default();
        }
        resolved
    }
    pub fn near(&self, p: Site, r: f32) -> bool {
        dist(self.player, p) < r
    }
    fn resonate(&mut self) {
        self.pulse = 60;
        self.sound = Sound::Echo;
        for (j, p) in BLOOMS.into_iter().enumerate() {
            if !self.progress.blooms.contains(j) && self.near(p, 14.) {
                self.tell("紋章が浮かんだ　光が消える前に調べる", Sound::Note(j));
                self.timeout = u16::from(self.pulse);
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
    pub fn interaction(&self) -> Option<Interaction> {
        let p = self.progress;
        let blooms = BLOOMS
            .into_iter()
            .enumerate()
            .filter(|(j, _)| !p.blooms.contains(*j))
            .map(|(j, site)| (Interaction::Bloom(j), site, 3.8));
        let bells = BELLS
            .into_iter()
            .enumerate()
            .filter(|_| !p.bridge && self.tune == 0)
            .map(|(j, site)| (Interaction::Bell(j), site, 3.8));
        let other = [
            (!p.canyon).then_some((Interaction::Altar, ALTAR, 4.)),
            (!p.relic).then_some((Interaction::Relic, RELIC, 4.)),
            (p.returned && !p.won).then_some((Interaction::Camp, CAMP, 5.)),
        ];
        nearest(
            [self.player.x(), self.player.z()],
            blooms.chain(bells).chain(other.into_iter().flatten()),
        )
    }
    fn interact(&mut self) {
        let Some(target) = self.interaction() else {
            return;
        };
        match target {
            Interaction::Bloom(j) => {
                if self.pulse > 0 {
                    self.progress.blooms.award(j);
                    self.progress.checkpoint = j as u8 + 1;
                    self.tell("花の紋章を記録した", Sound::Success);
                } else {
                    self.tell("近くで共鳴し、紋章を見つけよう", Sound::Quiet);
                }
            }
            Interaction::Bell(j) => {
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
            }
            Interaction::Altar => {
                if self.lifted {
                    self.progress.canyon = true;
                    self.progress.checkpoint = 5;
                    self.tell("渓谷の紋章を記録した", Sound::Success);
                } else {
                    self.tell("南岸の石の舟に乗ってここへ来よう", Sound::Miss);
                }
            }
            Interaction::Relic => {
                if self.progress.seals == 3 {
                    self.progress.relic = true;
                    self.progress.checkpoint = 7;
                    self.locked = false;
                    self.world.open_pass();
                    self.tell("遺物を手にした　東の洞窟が開いた", Sound::Success);
                } else {
                    self.tell("祭壇はまだ封印されている", Sound::Miss);
                }
            }
            Interaction::Camp => {
                self.progress.won = true;
                self.tell("谷の記録を持ち帰った", Sound::Finale);
            }
        }
    }
    /// Returns false while streaming the spawn floor. The host retains this input.
    pub fn tick(&mut self, i: Input) -> bool {
        self.sound = Sound::Quiet;
        if !self.world.update(self.player, self.clock) || !self.world.ready(self.player) {
            return false;
        }
        self.world.observe(self.player, self.view.forward);
        if self.progress.won || self.dead > 0 {
            return true;
        }
        self.clock += 1;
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
        let resolved = self.movement(i);
        if self.progress.unlocked() && self.progress.seals < 3 && self.near(ARENA, SENTINEL_RADIUS)
        {
            if self.progress.checkpoint != 6 {
                self.progress.checkpoint = 6;
                self.tell("赤い閃光で回避　青い隙に近くで共鳴", Sound::Warning);
            }
            let hit = self
                .sentinel
                .tick(self.player, self.motion.roll_tick(), &mut self.world);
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
        let mut resonate = false;
        if self.dead == 0 {
            if self.echo.tick(i.echo, self.motion.rolling() < 10, 5, 20) {
                resonate = true;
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
        if self
            .traveller
            .advance(
                &self.world.physics,
                self.player,
                &self.motion,
                resolved,
                resonate,
            )
            .expect("prepared traveller state")
            && matches!(self.sound, Sound::Quiet)
        {
            self.sound = Sound::Step;
        }
        // Pan up smoothly on approach so the giant's telegraph stays visible.
        let framing = if arena {
            ((18. - (self.sentinel.pos - self.player).length()) / 13.).clamp(0., 1.)
        } else {
            0.
        };
        let pivot = self.player + Vec3::Y * (1.45 + 0.48 * framing);
        let view = self
            .camera
            .follow(
                &self.world.physics,
                pivot,
                self.yaw,
                self.pitch - 0.17 * framing,
                0.12,
            )
            .unwrap();
        self.view = frame_traveller(&self.world.physics, pivot, view);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(feature = "memory-profiling", not(all(windows, feature = "desktop"))))]
    #[global_allocator]
    static HEAP: sashiko_heap::CountingAllocator<std::alloc::System> =
        sashiko_heap::CountingAllocator::new(std::alloc::System);

    #[test]
    fn close_wall_lifts_view_without_crossing_a_low_ceiling_or_changing_yaw() {
        use sashiko::{math::Pose3, physics::BodyKind};
        let mut world = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let pivot = Vec3::Y * 1.45;
        let mut camera = OrbitCamera::new(4.8, 0.25).unwrap();
        let free = camera.follow(&world, pivot, 0., 0., 1.).unwrap();
        assert_eq!(frame_traveller(&world, pivot, free).eye, free.eye);
        world
            .add_box(
                Pose3::from_translation(pivot + Vec3::Z * 0.4),
                Vec3::new(2., 4., 0.05),
                BodyKind::Fixed,
            )
            .unwrap();
        world.synchronize();
        let near = camera.follow(&world, pivot, 0., 0., 1.).unwrap();
        assert!(near.eye.z() < 0.2);
        let clear = frame_traveller(&world, pivot, near);
        assert!(clear.eye.y() > 3.5 && clear.forward.z() < -0.1);
        assert!(clear.forward.y() < -0.8);
        world
            .add_box(
                Pose3::from_translation(Vec3::Y * 2.3),
                Vec3::new(2., 0.1, 2.),
                BodyKind::Fixed,
            )
            .unwrap();
        world.synchronize();
        let low = frame_traveller(&world, pivot, near);
        assert!((1.95..2.01).contains(&low.eye.y()));
        assert!(low.forward.z() < 0.);
    }

    fn advance(g: &mut Game, input: Input) {
        while !g.tick(input) {
            std::thread::yield_now()
        }
    }

    #[test]
    fn spawn_stands_jump_lands_and_gameplay_timers_survive_a_layer_interruption() {
        use sashiko::animation::character::TravelState::*;
        let mut game = Game::new(Default::default());
        for _ in 0..14 {
            advance(&mut game, Input::default());
            assert_eq!(game.traveller.state(), Ground);
        }
        advance(
            &mut game,
            Input {
                jump: true,
                ..Default::default()
            },
        );
        assert_eq!(game.traveller.state(), Takeoff);
        let mut flight = false;
        let mut landing = false;
        for _ in 0..85 {
            advance(&mut game, Input::default());
            flight |= game.traveller.state() == Airborne;
            landing |= flight && game.traveller.state() == Landing;
        }
        assert!(flight && landing && game.traveller.state() == Ground);

        let idle = game.player;
        advance(
            &mut game,
            Input {
                echo: true,
                ..Default::default()
            },
        );
        let hand = Traveller::motions().endpoint("arm_l").unwrap();
        let start = game.traveller.pose().joint(hand).unwrap()[3][2];
        for _ in 0..16 {
            advance(&mut game, Input::default());
        }
        assert!(game.traveller.pose().joint(hand).unwrap()[3][2] > start + 0.12);
        assert!((game.player - idle).length() < 0.001);
        let begin = game.player;
        for i in 0..55 {
            advance(
                &mut game,
                Input {
                    dodge: true,
                    echo: i == 37,
                    ..Default::default()
                },
            );
            let expected = if i == 54 { 46 } else { 46u8.saturating_sub(i) };
            assert_eq!(game.motion.rolling(), expected);
            if i == 37 {
                assert_eq!(game.pulse, 60);
            }
            if i == 45 {
                let distance = Traveller::roll().iter().map(|d| d.forward).sum::<f32>();
                // The ground at camp slopes up. Collision may shorten the
                // step, but display root motion must never be added again.
                assert!((0.95 * distance..=distance + 0.001).contains(&(game.player - begin).x()));
            }
        }
        assert_eq!(game.traveller.tick(), game.clock);
    }

    #[test]
    fn bloom_hint_expires_when_the_inspection_window_closes() {
        let mut g = Game::new(Progress::default());
        g.player = at(BLOOMS[0]);
        let echo = Input {
            echo: true,
            ..Default::default()
        };
        let inspect = Input {
            use_item: true,
            ..Default::default()
        };
        advance(&mut g, echo);
        assert_eq!(g.pulse, 60);
        for _ in 1..60 {
            advance(&mut g, Input::default());
        }
        assert!(g.timeout > 0 && g.pulse == 1);
        advance(&mut g, Input::default());
        assert_eq!((g.timeout, g.pulse), (0, 0));
        advance(&mut g, inspect);
        assert!(!g.progress.blooms.contains(0));
        advance(&mut g, echo);
        advance(&mut g, inspect);
        assert!(g.progress.blooms.contains(0));
        assert!(g.timeout > u16::from(g.pulse));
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
            blooms: Objectives::completed(),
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
            blooms: Objectives::completed(),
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
