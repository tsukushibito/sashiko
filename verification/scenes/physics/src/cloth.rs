//! Shared poses and cloth inputs for the viewer and headless measurements.
use crate::Result;
use sashiko::{
    animation::{
        LocalBuffer, PoseWorkspace, Skeleton,
        garment::{Bone, Garment},
    },
    math::{Pose3, Rotation3, Vec3},
    physics::cloth::{Capsule, Cloth, ClothAsset, Fabric, Particle, Settings, Step},
};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Motion {
    #[default]
    Lift,
    Swing,
    Bend,
    Stop,
    Turn,
    Teleport,
}
pub const MOTIONS: [Motion; 6] = [
    Motion::Lift,
    Motion::Swing,
    Motion::Bend,
    Motion::Stop,
    Motion::Turn,
    Motion::Teleport,
];

#[derive(Clone, Copy, Default)]
pub struct Action {
    pub motion: Motion,
    pub wind: u8,
    pub gusts: bool,
}

const SHOULDER: Vec3 = Vec3::new(0.16, 1.3, 0.);
const UPPER: f32 = 0.26;
const LOWER: f32 = 0.23;
const DT: f32 = 1. / 60.;

#[derive(Clone, Copy)]
struct Actor {
    root: Pose3,
    upper: Vec3,
    lower: Vec3,
    stride: f32,
    wind: Vec3,
    cut: bool,
}

impl Actor {
    fn at(action: Action, tick: u64) -> Self {
        let t = tick as f32 * DT;
        let mut angle = 0.;
        let mut bend = 0.;
        let mut yaw = 0.;
        let mut offset = Vec3::ZERO;
        let mut stride = 0.;
        let mut cut = false;
        let pulse = |t: f32| 0.5 - 0.5 * (t * PI).cos();
        match action.motion {
            Motion::Lift => angle = 0.66 * (t * PI * 0.5).sin(),
            Motion::Swing => angle = 0.72 * (t * TAU * 1.6).sin(),
            Motion::Bend => bend = 1.36 * pulse(t * 0.5),
            Motion::Stop => {
                offset = Vec3::Z * (3.6 * t.min(1.));
                if t < 1. {
                    stride = 0.21 * (t * TAU * 2.).sin();
                }
            }
            Motion::Turn => yaw = PI * pulse((t * 2.).min(1.)),
            Motion::Teleport => {
                if tick >= 60 {
                    offset = Vec3::new(6., 0., 2.);
                }
                cut = tick == 60;
            }
        }
        let dir = |a: f32| Vec3::new(a.cos(), a.sin(), 0.);
        let speed = f32::from(action.wind)
            * if action.gusts {
                0.35 + 0.65 * pulse(t * 1.5)
            } else {
                1.
            };
        Self {
            root: Pose3::new(offset, Rotation3::from_axis_angle(Vec3::Y, yaw).unwrap()),
            upper: dir(angle),
            lower: dir(angle + bend),
            stride,
            wind: Vec3::new(0.6, 0., -0.8) * speed,
            cut,
        }
    }
    fn arm(&self, d: f32) -> Vec3 {
        SHOULDER + self.upper * d.min(UPPER) + self.lower * (d - UPPER).max(0.)
    }
    fn seam(self, d: f32) -> Vec3 {
        let normal = |dir: Vec3| Vec3::new(-dir.y(), dir.x(), 0.);
        let up = normal(self.upper);
        let fore = normal(self.lower);
        // Miter the inside corner so the top seam clears both arm capsules.
        let elbow = (up + fore) / (1. + up.dot(fore));
        let offset = if d <= UPPER {
            up + (elbow - up) * (d / UPPER)
        } else {
            elbow + (fore - elbow) * ((d - UPPER) / (LOWER - 0.025))
        };
        self.arm(d) + offset * 0.065
    }
    fn body(self, skirt: bool) -> [Capsule; 3] {
        let cap = |a, b, r| Capsule {
            a: self.root.transform_point(a),
            b: self.root.transform_point(b),
            radii: [r; 2],
        };
        if skirt {
            let leg = |side: f32| {
                cap(
                    Vec3::new(side * 0.084, 1., 0.),
                    Vec3::new(side * 0.088, 0.46, side * self.stride),
                    0.072,
                )
            };
            [
                cap(Vec3::Y * 1.02, Vec3::Y * 1.31, 0.137),
                leg(-1.),
                leg(1.),
            ]
        } else {
            [
                cap(Vec3::Y * 0.85, Vec3::Y * 1.27, 0.137),
                cap(SHOULDER, self.arm(UPPER), 0.049),
                cap(self.arm(UPPER), self.arm(UPPER + LOWER), 0.042),
            ]
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut {
    Sleeve,
    Fine,
    Skirt,
}
impl Cut {
    pub fn dimensions(self) -> (usize, usize) {
        match self {
            Self::Sleeve => (4, 4),
            Self::Fine => (14, 13),
            Self::Skirt => (20, 8),
        }
    }
    fn point(self, i: usize, actor: Actor) -> Particle {
        let (cols, rows) = self.dimensions();
        let row = i / cols;
        let col = i % cols;
        let v = row as f32 / (rows - 1) as f32;
        let (p, max_distance) = if self == Self::Skirt {
            let (s, c) = (TAU * col as f32 / cols as f32).sin_cos();
            (
                Vec3::new(
                    (0.186 + 0.085 * v) * c,
                    1.04 - 0.46 * v,
                    (0.16 + 0.085 * v) * s,
                ),
                0.24 * v,
            )
        } else {
            // Four longitudinal seams on the coarse tube. Put one row exactly
            // at the elbow and subdivide the same panels on the finer mesh.
            let d = if v <= 2. / 3. {
                UPPER * v * 1.5
            } else {
                UPPER + (v * 3. - 2.) * (LOWER - 0.025)
            };
            let side = cols / 2;
            let front = col < side;
            let depth = if front { col } else { cols - 1 - col } as f32 / (side - 1) as f32;
            let z = if front { 0.067 } else { -0.067 };
            (
                actor.seam(d) + Vec3::new(0., -0.30 * depth, z),
                0.12 * depth,
            )
        };
        Particle {
            rest: actor.root.transform_point(p),
            max_distance,
        }
    }
}

pub struct Rig {
    local: LocalBuffer,
    pub pose: PoseWorkspace,
    layer: Garment,
    rest: Vec<Vec3>,
}

impl Rig {
    fn new(asset: &ClothAsset) -> Result<Self> {
        let (cols, rows) = Cut::Sleeve.dimensions();
        let joints = cols * (rows - 1);
        let skeleton = Skeleton::new((0..joints).map(|i| i.checked_sub(cols)).collect())?;
        let bones: Vec<_> = (0..joints)
            .map(|i| Bone {
                joint: i,
                start: i,
                end: i + cols,
                neighbor: Some(i / cols * cols + (i + 1) % cols),
            })
            .collect();
        Ok(Self {
            local: LocalBuffer::new(&skeleton),
            pose: PoseWorkspace::all(&skeleton),
            layer: Garment::new(&skeleton, asset, &bones)?,
            rest: asset.particles().iter().map(|p| p.rest).collect(),
        })
    }
    pub fn weights(i: usize) -> ([usize; 2], [f32; 2]) {
        let (cols, rows) = Cut::Sleeve.dimensions();
        let joints = cols * (rows - 1);
        let j = if i >= joints { i - cols } else { i };
        let blend = i >= cols && i < joints;
        (
            [j, j.saturating_sub(cols)],
            if blend { [0.5, 0.5] } else { [1., 0.] },
        )
    }
    fn update(&mut self, positions: &[Vec3]) -> Result<()> {
        // Identity bind matrices. Each layer delta is a mesh-space skin matrix.
        self.local.sample().evaluate(&mut self.pose)?;
        self.layer
            .apply(&mut self.pose, Pose3::IDENTITY, &self.rest, positions)?;
        Ok(())
    }
}

pub struct Sample {
    pub rig: Option<Rig>,
    pub cut: Cut,
    pub cloth: Cloth,
    pub body: [Capsule; 3],
    targets: Vec<Vec3>,
}
impl Sample {
    fn new(cut: Cut) -> Result<Self> {
        let actor = Actor::at(Action::default(), 0);
        let (cols, rows) = cut.dimensions();
        let particles: Vec<_> = (0..cols * rows).map(|i| cut.point(i, actor)).collect();
        let mut fabric = Fabric {
            radius: if cut == Cut::Sleeve { 0.013 } else { 0.009 },
            contact_spacing: Some(0.055),
            ..Fabric::default()
        };
        if cut != Cut::Skirt {
            fabric.shear = 9.;
            fabric.bend = 1.;
        }
        let asset = ClothAsset::tube(&particles, cols, fabric)?;
        let rig = if cut == Cut::Sleeve {
            Some(Rig::new(&asset)?)
        } else {
            None
        };
        let cloth = Cloth::new(
            asset,
            Settings {
                substeps: 8,
                damping_per_second: 4.,
                ..Settings::default()
            },
        )?;
        Ok(Self {
            cut,
            rig,
            cloth,
            body: actor.body(cut == Cut::Skirt),
            targets: vec![Vec3::ZERO; particles.len()],
        })
    }
    fn update(&mut self, actor: Actor, activate: bool) -> Result<()> {
        for (i, p) in self.targets.iter_mut().enumerate() {
            *p = self.cut.point(i, actor).rest;
        }
        let body = actor.body(self.cut == Cut::Skirt);
        let step = Step {
            root: actor.root,
            targets: &self.targets,
            previous: &self.body,
            current: &body,
            ground: Some(0.),
            gravity: -Vec3::Y * 9.81,
            wind: actor.wind,
            seconds: DT,
        };
        if activate {
            self.cloth.settle(step, 24)?;
        } else if actor.cut {
            self.cloth.teleport(&self.targets, actor.root)?;
        } else {
            self.cloth.step(step)?;
        }
        if let Some(rig) = &mut self.rig {
            rig.update(self.cloth.positions())?;
        }
        self.body = body;
        Ok(())
    }
}

pub struct Display {
    pub action: Action,
    pub samples: [Sample; 3],
    pub tick: u64,
    pub root: Pose3,
}
impl Display {
    pub fn new() -> Result<Self> {
        Ok(Self {
            action: Action::default(),
            samples: [
                Sample::new(Cut::Sleeve)?,
                Sample::new(Cut::Fine)?,
                Sample::new(Cut::Skirt)?,
            ],
            tick: 0,
            root: Pose3::IDENTITY,
        })
    }
    pub fn advance(&mut self, tick: u64) -> Result<()> {
        let actor = Actor::at(self.action, tick);
        self.root = actor.root;
        self.tick = tick;
        for s in &mut self.samples {
            s.update(actor, tick == 0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skinned_cuff_clears_the_bent_arm() -> Result<()> {
        let mut display = Display::new()?;
        display.action.motion = Motion::Bend;
        for tick in 0..=105 {
            display.advance(tick)?;
        }
        let mut metrics = Metrics::default();
        for sample in &display.samples {
            metrics.measure(sample);
        }
        assert!(metrics.depth < 0.001 && metrics.surface < 0.002);
        Ok(())
    }
}

#[cfg(any(test, not(all(windows, feature = "desktop"))))]
#[derive(Default)]
pub struct Metrics {
    pub depth: f32,
    pub surface: f32,
    pub strain: f32,
    pub residual: f32,
}
#[cfg(any(test, not(all(windows, feature = "desktop"))))]
impl Metrics {
    pub fn measure(&mut self, s: &Sample) {
        let asset = s.cloth.asset();
        let p = s.cloth.positions();
        let rest = asset.particles();
        let n = s.cut.dimensions().0;
        for (i, &x) in p.iter().enumerate() {
            for body in s.body {
                self.depth = self.depth.max(asset.radius() - body.distance(x));
            }
            let mut edge = |j: usize| {
                let ratio = x.distance_squared(p[j]) / rest[i].rest.distance_squared(rest[j].rest);
                self.strain = self.strain.max(ratio.sqrt() - 1.);
            };
            edge(if i % n == n - 1 { i + 1 - n } else { i + 1 });
            if i >= n {
                edge(i - n);
            }
        }
        self.residual = p
            .iter()
            .zip(s.cloth.previous_positions())
            .map(|(x, y)| x.distance_squared(*y))
            .fold(0., f32::max)
            .sqrt();
        let vertex = |i: usize| {
            let Some(rig) = &s.rig else { return p[i] };
            let (joints, weights) = Rig::weights(i);
            let mut point = Vec3::ZERO;
            for (j, w) in joints.into_iter().zip(weights) {
                let m = rig.pose.joint(j).unwrap();
                let [x, y, z] = rest[i].rest.to_array();
                point += Vec3::from_array(std::array::from_fn(|k| {
                    m[0][k] * x + m[1][k] * y + m[2][k] * z + m[3][k]
                })) * w;
            }
            point
        };
        // Sample the rendered triangles, including their edges and vertices.
        // This is a lower bound on peak surface penetration, not a CCD proof.
        let divisions = if s.rig.is_some() { 12 } else { 3 };
        for tri in asset.triangles() {
            let [a, b, c] = tri.map(vertex);
            for i in 0..=divisions {
                for j in 0..=divisions - i {
                    let x = a + ((b - a) * i as f32 + (c - a) * j as f32) / divisions as f32;
                    for body in s.body {
                        self.surface = self.surface.max(-body.distance(x));
                    }
                }
            }
        }
    }
}
