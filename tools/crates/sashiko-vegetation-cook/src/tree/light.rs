//! A sparse canopy rebuilt once per growing season. No hash table iteration
//! affects the simulation. Crowding and light are always read from last winter.
use super::{Bud, Design, GrowthEnvironment, Habitat, Segment, Simulation};
use crate::Vec3;
use std::collections::HashMap;

pub(super) struct Canopy<'a> {
    env: &'a GrowthEnvironment,
    cells: HashMap<[i32; 3], u16>,
    voxel: f32,
    neighbours: Vec<Vec3>,
    height: f32,
    sun: Vec3,
    mode: Simulation,
}

#[derive(Clone, Copy)]
pub(super) struct Light {
    pub amount: f32,
    pub direction: Vec3,
}

impl<'a> Canopy<'a> {
    pub fn new(design: &'a Design) -> Self {
        Self {
            env: &design.environment,
            cells: HashMap::new(),
            voxel: design.growth.voxel_m,
            neighbours: design.environment.neighbours().collect(),
            height: 0.,
            sun: design.environment.sun.normalize_or_zero(),
            mode: design.growth.simulation,
        }
    }

    fn key(&self, p: Vec3) -> [i32; 3] {
        (p / self.voxel).to_array().map(|v| v.floor() as i32)
    }

    pub fn habitat(&self) -> Habitat {
        self.env.habitat
    }
    pub fn update(&mut self, segments: &[Segment]) {
        self.cells.clear();
        self.height = 0.;
        for s in segments {
            self.height = self.height.max(s.tip.y());
            if !matches!(s.bud, Bud::Spent | Bud::Dead) {
                let key = self.key(s.tip);
                let n = self.cells.entry(key).or_default();
                *n = n.saturating_add(1);
            }
        }
    }

    fn count(&self, p: Vec3) -> f32 {
        self.cells.get(&self.key(p)).copied().unwrap_or(0) as f32
    }

    /// Soft crown envelopes representing trees of similar age.
    fn neighbour_cover(&self, p: Vec3) -> f32 {
        let radius = (self.height * 0.33).min(self.env.neighbour_distance_m * 0.65);
        if radius < 0.1 || p.y() > self.height * 1.1 {
            return 0.;
        }
        let ground = Vec3::new(p.x(), 0., p.z());
        let d = self
            .neighbours
            .iter()
            .map(|&center| ground.distance_squared(center))
            .fold(f32::INFINITY, f32::min);
        (1.3 - d / (radius * radius)).clamp(0., 1.)
    }

    pub fn space(&self, p: Vec3) -> f32 {
        if self.mode == Simulation::Architecture {
            return 1.;
        }
        (1. - self.neighbour_cover(p) * 0.95) / (1. + 0.46 * self.count(p))
    }

    pub fn clear(&self, a: Vec3, b: Vec3) -> bool {
        if b.y() <= 0. {
            return false;
        }
        let ab = b - a;
        self.env.obstacles.iter().all(|o| {
            let t = ((o.center - a).dot(ab) / ab.dot(ab).max(1e-12)).clamp(0., 1.);
            o.center.distance_squared(a + ab * t) > o.radius * o.radius
        })
    }

    /// Direct light plus four diffuse sky samples. Exposure decreases with
    /// intervening shoots, with fractional transmission inside other crowns.
    fn ray(&self, p: Vec3, dir: Vec3) -> f32 {
        let step = dir * self.voxel;
        let mut density = 0.;
        for i in 1..=10 {
            let q = p + step * i as f32;
            if q.y() > self.height + 0.01 {
                break;
            }
            density += self.count(q).min(4.) / (1. + 0.16 * i as f32);
        }
        let distance = (self.env.neighbour_distance_m * 1.3).max(self.height);
        if !self.clear(p, p + dir * distance) {
            return 0.;
        }
        let mut cover = 0.0_f32;
        for i in 1..=3 {
            let q = p + dir * (self.env.neighbour_distance_m * 0.48 * i as f32);
            cover = cover.max(self.neighbour_cover(q));
        }
        (1. - cover * 0.8) / (1. + 0.72 * density)
    }

    pub fn sample(&self, p: Vec3) -> Light {
        if !matches!(self.mode, Simulation::Light | Simulation::Full) {
            return Light {
                amount: 1.,
                direction: Vec3::ZERO,
            };
        }
        let direct = self.ray(p, self.sun);
        let mut direction = self.sun * (0.36 * direct);
        let mut amount = direct * 0.36;
        for axis in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
            let dir = axis * 0.8 + Vec3::Y * 0.6;
            let weight = self.ray(p, dir) * 0.16;
            amount += weight;
            direction += dir * weight;
        }
        Light {
            amount: amount.clamp(0., 1.),
            direction: direction.normalize_or_zero(),
        }
    }
}
