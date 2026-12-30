//! Optional detour in the recorded playthrough. Only the controller changes.
//! The hunter still has to negotiate the terrain and the two bridge decks.
use crate::{
    Game, Result,
    game::{Action, EYE_HEIGHT, foot::Sole, sight::Pan},
    pilot,
    trail::{Chapter, Ground, flat, heading},
};
use sashiko::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leg {
    Outbound,
    Ascent,
    Lookout,
    Descent,
    Pursuit,
    Return,
}

pub struct Trek {
    path: Vec<Vec3>,
    at: usize,
    hold: u16,
    pan: Pan,
    pub leg: Leg,
    pub walked: f32,
    pub shortest_arm: f32,
    pub occluded: usize,
    pub highest_step: f32,
    pub max_swing: f32,
    pub max_gap: f32,
    pub boot_error: f32,
    pub max_boot_error: f32,
}

impl Trek {
    pub fn new(game: &Game, ground: &impl Ground, route: &[[f32; 2]]) -> Result<Self> {
        let start = game.trail.destination(Chapter::Warrior);
        if route.len() < 2 || route[0] != [start.x(), start.z()] {
            return Err("the saddle path must start on the logging road".into());
        }
        // Include the end of the logging road. A ranged shot can finish
        // the warrior encounter before the hunter reaches the junction.
        let mut path: Vec<_> = game
            .trail
            .marks
            .iter()
            .rev()
            .take_while(|mark| flat(mark.feet - start).length() < 32.)
            .skip(1)
            .map(|mark| mark.feet)
            .collect();
        path.reverse();
        path.reserve(route.len());
        for &p in route {
            path.push(ground.stand(p)?);
        }
        Ok(Self {
            path,
            at: 0,
            hold: 0,
            pan: Pan::default(),
            leg: Leg::Outbound,
            walked: 0.,
            shortest_arm: f32::INFINITY,
            occluded: 0,
            highest_step: 0.,
            max_swing: 0.,
            max_gap: 0.,
            boot_error: 0.,
            max_boot_error: 0.,
        })
    }

    pub fn finished(&self, game: &Game) -> bool {
        self.leg == Leg::Return
            && pilot::finished(game)
            && game.hunter.feet.distance_squared(game.trail.start()) <= 2.25
    }

    pub fn input(&mut self, game: &Game) -> Action {
        let feet = game.hunter.feet;
        if self.leg == Leg::Outbound && game.chapter == Chapter::Chase {
            self.leg = Leg::Ascent;
            self.at = (0..self.path.len())
                .min_by(|&a, &b| {
                    self.path[a]
                        .distance_squared(feet)
                        .total_cmp(&self.path[b].distance_squared(feet))
                })
                .unwrap();
        }
        if self.leg == Leg::Pursuit && pilot::finished(game) {
            self.leg = Leg::Return;
        }
        if !matches!(self.leg, Leg::Ascent | Leg::Lookout | Leg::Descent) {
            return pilot::input(game);
        }
        while self.at + 1 < self.path.len() && flat(self.path[self.at] - feet).length() < 0.44 {
            self.at += 1;
        }
        let d = self.path[self.at] - feet;
        let distance = flat(d).length();
        if self.at + 1 == self.path.len() && distance < 0.24 {
            if self.leg == Leg::Descent {
                self.leg = Leg::Pursuit;
                return pilot::input(game);
            }
            self.leg = Leg::Lookout;
            // Pause and look down the valley, then turn on the spot.
            self.hold += 1;
            if self.hold <= 210 {
                let toward = game.trail.destination(Chapter::Hart) - feet;
                let angle = heading(toward) - 0.39 * (self.hold as f32 * 0.023).sin();
                return self.steer(game, angle, -0.21, false);
            }
            self.leg = Leg::Descent;
            self.path.reverse();
            self.at = 1;
            return Action::default();
        }
        // Steer towards the next point, looking over a few metres of
        // grade so each tiny change of the ground normal stays out of pitch.
        let mut ahead = self.at;
        while ahead + 1 < self.path.len() && flat(self.path[ahead] - feet).length() < 3.8 {
            ahead += 1;
        }
        let slope = self.path[ahead] - feet;
        let pitch = slope.y().atan2(flat(slope).length().max(1.)) * 0.61 - 0.226;
        self.steer(game, heading(d), pitch.clamp(-0.49, 0.025), true)
    }

    fn steer(&mut self, game: &Game, yaw: f32, pitch: f32, advance: bool) -> Action {
        let v = game.view;
        let forward = advance && (yaw - v.yaw).cos() > 0.993;
        Action {
            movement: [0., f32::from(forward)],
            // See the uphill cut at normal speed. Stress the same bends
            // and the far transitions in reverse at a sprint.
            sprint: self.leg == Leg::Descent,
            look: self.pan.follow([v.yaw, v.pitch], [yaw, pitch], 0.041),
            ..Action::default()
        }
    }

    pub fn observe(
        &mut self,
        game: &Game,
        old: Vec3,
        eye: Vec3,
        ground: &impl Ground,
    ) -> Result<()> {
        let p = game.hunter.feet;
        let arm = game.view.eye - p - Vec3::Y * EYE_HEIGHT;
        self.walked += flat(p - old).length();
        self.shortest_arm = self.shortest_arm.min(arm.length());
        self.highest_step = self.highest_step.max((p.y() - old.y()).abs());
        self.max_swing = self.max_swing.max((eye - game.view.eye).length());
        let pivot = p + Vec3::Y * EYE_HEIGHT;
        if (ground.boom(pivot, game.view.eye, 0.115) - game.view.eye).length() > 0.01 {
            self.occluded += 1;
        }
        let support = ground
            .hit(p + Vec3::Y * 0.25, -Vec3::Y * 0.75)
            .ok_or_else(|| format!("no ground under hunter at {p:?}"))?;
        self.max_gap = self.max_gap.max((p.y() - support.y()).abs());
        self.boot_error = 0.;
        for side in [-1., 1.] {
            let boot = Sole::at(&game.hunter, side, ground);
            if boot.lift == 0. {
                let gap = boot
                    .clearance()
                    .ok_or_else(|| format!("unsupported stance at tick {}", game.ticks))?;
                self.boot_error = self.boot_error.max(gap.abs());
            }
        }
        self.max_boot_error = self.max_boot_error.max(self.boot_error);
        if (p - old).length() > 0.45 || !game.view.eye.length().is_finite() {
            return Err(format!("discontinuous trek at tick {} near {p:?}", game.ticks).into());
        }
        if matches!(self.leg, Leg::Ascent | Leg::Descent) && (p - self.path[self.at]).length() > 17.
        {
            return Err(format!("left the mountain trail at {p:?}").into());
        }
        Ok(())
    }

    pub fn verify(&self, game: &Game) -> Result<()> {
        println!(
            "Trek {:?} • {:.1} m • shortest arm {:.3} m • occluded {} ticks • highest step {:.3} m • largest eye step {:.3} m • maximum support gap {:.3} m",
            self.leg,
            self.walked,
            self.shortest_arm,
            self.occluded,
            self.highest_step,
            self.max_swing,
            self.max_gap
        );
        println!("Largest stance contact error {:.4} m", self.max_boot_error);
        if !self.finished(game)
            || self.occluded != 0
            || self.shortest_arm < 1.5
            || self.max_swing > 0.52
            || self.highest_step > 0.14
            || self.max_gap > 0.16
            || self.max_boot_error > 0.025
        {
            return Err("incomplete trek, camera obstruction or lost ground contact".into());
        }
        Ok(())
    }
}
