//! Game landmarks in the published Satoyama Valley metre coordinates.
//! Heights, including the bridge deck, come from the playable collision surface.
use crate::{Result, combat::Kind};
use sashiko::{landscape::TerrainRuntime, math::Vec3};

pub trait Ground {
    fn stand(&self, xz: [f32; 2]) -> Result<Vec3>;
    fn walk(&self, feet: Vec3, step: Vec3) -> Vec3;
    fn hit(&self, origin: Vec3, delta: Vec3) -> Option<Vec3>;
    fn boom(&self, pivot: Vec3, goal: Vec3, radius: f32) -> Vec3;
    fn brush(&self) -> crate::game::sight::Brush;
}

impl Ground for TerrainRuntime {
    fn stand(&self, xz: [f32; 2]) -> Result<Vec3> {
        self.feet(xz)
    }
    fn walk(&self, feet: Vec3, step: Vec3) -> Vec3 {
        let next = self.walk(feet, step);
        if self.query([next.x(), next.z()]).is_some() {
            next
        } else {
            feet
        }
    }
    fn hit(&self, origin: Vec3, delta: Vec3) -> Option<Vec3> {
        self.ray(origin, delta)
    }
    fn boom(&self, pivot: Vec3, goal: Vec3, radius: f32) -> Vec3 {
        self.camera_position(pivot, goal, radius)
    }
    fn brush(&self) -> crate::game::sight::Brush {
        crate::game::sight::Brush::new(self)
    }
}

pub fn flat(p: Vec3) -> Vec3 {
    Vec3::new(p.x(), 0., p.z())
}

pub fn forward(yaw: f32) -> Vec3 {
    let (s, c) = yaw.sin_cos();
    Vec3::new(s, 0., -c)
}

pub fn heading(d: Vec3) -> f32 {
    d.x().atan2(-d.z())
}

pub fn turn(yaw: f32, target: f32, step: f32) -> f32 {
    let delta = target - yaw;
    yaw + delta.sin().atan2(delta.cos()).clamp(-step, step)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Chapter {
    Fields,
    Hounds,
    Mud,
    Crossing,
    Warrior,
    Chase,
    Hart,
    Rain,
}

use Chapter::*;

impl Chapter {
    pub fn enemy(self) -> Option<Kind> {
        Some(match self {
            Fields => Kind::Straw,
            Hounds => Kind::Hound,
            Mud => Kind::Mud,
            Warrior => Kind::Warrior,
            Hart => Kind::Hart,
            Crossing | Chase | Rain => return None,
        })
    }

    pub fn next(self) -> Self {
        match self {
            Fields => Hounds,
            Hounds => Mud,
            Mud => Crossing,
            Crossing => Warrior,
            Warrior => Chase,
            Chase => Hart,
            Hart | Rain => Rain,
        }
    }

    fn landmark(self) -> usize {
        match self {
            Fields => TARGET,
            Hounds => PACK,
            Mud => BANK,
            Crossing | Chase => DECK,
            Warrior => PASS,
            Hart => MEADOW,
            Rain => HOME,
        }
    }
}

// The whole route is reversible. The white stag runs back along these same tracks.
const HOME: usize = 0;
const TARGET: usize = 2;
const PACK: usize = 8;
const MEADOW: usize = 14;
const BANK: usize = 20;
const DECK: usize = 21;
const PASS: usize = 28;
const ROAD: [[f32; 2]; PASS + 1] = [
    [-137., 241.],
    [-127., 220.],
    [-115., 210.],
    [-104., 190.],
    [-94., 170.],
    [-76., 148.],
    [-59., 133.],
    [-41., 108.],
    [-34., 83.],
    [-18., 61.],
    [4., 45.],
    [11., 34.],
    [13.25, 22.],
    [14.79, 16.25],
    [16.93, 13.17],
    [18.91, 11.47],
    [22.45, 9.2],
    [28.4, 6.2],
    [34.3, -2.5],
    [41., -1.3],
    [52., 0.],
    [66., 0.],
    [77., 0.],
    [93., 2.],
    [110., 12.],
    [119., -4.],
    [139., -13.],
    [162., -12.],
    [175., -23.],
];

#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub feet: Vec3,
    pub direction: Vec3,
}

pub struct Trail {
    pub marks: Vec<Mark>,
    knots: [usize; ROAD.len()],
}

impl Trail {
    pub fn read(ground: &impl Ground) -> Result<Self> {
        let mut marks = Vec::new();
        let mut knots = [0; ROAD.len()];
        for (i, pair) in ROAD.windows(2).enumerate() {
            let [x, z] = pair[0];
            let [a, b] = pair[1];
            let delta = Vec3::new(a - x, 0., b - z);
            let steps = (delta.length() / 1.65).ceil() as usize;
            knots[i] = marks.len();
            for j in 0..steps {
                let p = Vec3::new(x, 0., z) + delta * (j as f32 / steps as f32);
                let feet = ground.stand([p.x(), p.z()])?;
                marks.push(Mark {
                    feet,
                    direction: delta.normalize_or_zero(),
                });
            }
        }
        knots[PASS] = marks.len();
        marks.push(Mark {
            feet: ground.stand(ROAD[PASS])?,
            direction: marks.last().unwrap().direction,
        });
        Ok(Self { marks, knots })
    }

    pub fn start(&self) -> Vec3 {
        self.marks[0].feet
    }

    pub fn goal(&self, chapter: Chapter) -> usize {
        self.knots[chapter.landmark()]
    }

    pub fn destination(&self, chapter: Chapter) -> Vec3 {
        self.marks[self.goal(chapter)].feet
    }

    // A ranged hit can advance the chapter well before the landmark. Players
    // can also backtrack or pass a turn. Always resume at their actual feet.
    pub fn nearest(&self, p: Vec3) -> usize {
        let distance = |i: usize| self.marks[i].feet.distance_squared(p);
        (0..self.marks.len())
            .min_by(|&i, &j| distance(i).total_cmp(&distance(j)))
            .unwrap()
    }

    pub fn guide(&self, chapter: Chapter, near: usize, steps: usize) -> Vec3 {
        let goal = self.goal(chapter);
        let next = if near < goal {
            (near + steps).min(goal)
        } else {
            near.saturating_sub(steps).max(goal)
        };
        self.marks[next].feet
    }
}
