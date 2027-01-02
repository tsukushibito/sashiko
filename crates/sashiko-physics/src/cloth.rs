//! Display-only small-step XPBD. No world, renderer or weather state.
mod asset;
mod contact;
pub use asset::{ClothAsset, Fabric, Particle};
pub use contact::Capsule;
use sashiko_math::{Pose3, Rotation3, Vec3};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Asset,
    Input,
    Numerical,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cloth error: {self:?}")
    }
}
impl std::error::Error for Error {}

/// Inertia shares are in [0,1]. At one, free particles keep their world motion.
/// At zero they move with the corresponding motion. Speed is relative to that frame.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub substeps: u8,
    pub translation_inertia: f32,
    pub rotation_inertia: f32,
    /// Inertia for the part of target motion left after removing the rigid root motion.
    pub deformation_inertia: f32,
    pub max_speed: f32,
    pub damping_per_second: f32,
    pub friction: f32,
    /// Allow links and tethers to span the animated pose.
    pub follow_target_lengths: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            substeps: 4,
            translation_inertia: 0.6,
            rotation_inertia: 0.5,
            deformation_inertia: 1.,
            max_speed: 8.,
            damping_per_second: 3.,
            friction: 0.45,
            follow_target_lengths: false,
        }
    }
}

/// One fixed tick in world space, using metres and seconds. Targets follow
/// asset order. Pair each collider with the same slot in the previous tick.
/// Sample wind at the garment, in m/s, without subtracting actor velocity.
#[derive(Clone, Copy)]
pub struct Step<'a> {
    pub targets: &'a [Vec3],
    /// Outward world unit normals, one per target iff any particle has a backstop.
    pub normals: Option<&'a [Vec3]>,
    pub root: Pose3,
    pub previous: &'a [Capsule],
    pub current: &'a [Capsule],
    /// Horizontal floor height in metres.
    pub ground: Option<f32>,
    pub gravity: Vec3,
    pub wind: Vec3,
    pub seconds: f32,
}

fn valid_point(v: Vec3) -> bool {
    v.dot(v).is_finite()
}
fn lerp(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a * (1. - t) + b * t
}
fn limited(v: Vec3, max: f32) -> Vec3 {
    let square = v.dot(v);
    if square > max * max {
        v * (max / square.sqrt())
    } else {
        v
    }
}

/// Prepared storage belongs to one garment. Only successful ticks are published.
pub struct Cloth {
    asset: Arc<ClothAsset>,
    settings: Settings,
    root: Pose3,
    targets: Vec<Vec3>,
    normals: Vec<Vec3>,
    following: Option<PoseLengths>,
    deformation: Vec<Vec3>,
    last: Vec<Vec3>,
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
    work: Work,
}

// Only garments that follow the pose need a writable copy of the lengths.
struct PoseLengths {
    constraints: asset::Constraints,
    pose: Vec<Vec3>,
}
impl PoseLengths {
    fn update(&mut self, rest: &asset::Constraints) {
        let distance = |a: usize, b: usize| self.pose[a].distance_squared(self.pose[b]).sqrt();
        for (link, base) in self.constraints.links.iter_mut().zip(&rest.links) {
            let d = distance(link.a, link.b);
            link.length = base.length.max(d);
            // A shortened pose may fold freely up to the original length.
            link.min_length = d;
        }
        for (t, base) in self.constraints.tethers.iter_mut().zip(&rest.tethers) {
            t.limit = base.limit.max(distance(t.pin, t.end));
        }
    }
}

struct Substep<'a> {
    input: Step<'a>,
    targets: &'a [Vec3],
    normals: &'a [Vec3],
    start: f32,
    end: f32,
    h: f32,
}

struct Work {
    x: Vec<Vec3>,
    v: Vec<Vec3>,
    before: Vec<Vec3>,
    carried: Vec<Vec3>,
    relative_air: Vec<Vec3>,
}

impl Cloth {
    pub fn new(asset: Arc<ClothAsset>, settings: Settings) -> Result<Self, Error> {
        if settings.substeps == 0
            || !(0.0..=1.).contains(&settings.translation_inertia)
            || !(0.0..=1.).contains(&settings.rotation_inertia)
            || !(0.0..=1.).contains(&settings.deformation_inertia)
            || settings.max_speed <= 0.
            || ![
                settings.max_speed,
                settings.friction,
                settings.damping_per_second,
            ]
            .iter()
            .all(|x| x.is_finite() && *x >= 0.)
        {
            return Err(Error::Input);
        }
        let positions: Vec<_> = asset.particles.iter().map(|p| p.rest).collect();
        let zero = vec![Vec3::ZERO; positions.len()];
        Ok(Self {
            normals: Vec::with_capacity(if asset.has_backstop {
                positions.len()
            } else {
                0
            }),
            following: settings.follow_target_lengths.then(|| PoseLengths {
                constraints: asset.constraints.clone(),
                pose: zero.clone(),
            }),
            deformation: if settings.deformation_inertia < 1. {
                zero.clone()
            } else {
                Vec::new()
            },
            asset,
            settings,
            root: Pose3::IDENTITY,
            targets: positions.clone(),
            last: positions.clone(),
            positions,
            velocities: zero.clone(),
            work: Work {
                x: zero.clone(),
                v: zero.clone(),
                before: zero.clone(),
                carried: zero.clone(),
                relative_air: zero,
            },
        })
    }
    pub fn asset(&self) -> &ClothAsset {
        &self.asset
    }
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }
    pub fn previous_positions(&self) -> &[Vec3] {
        &self.last
    }
    pub fn interpolate(&self, alpha: f32, out: &mut [Vec3]) -> Result<(), Error> {
        if !(0.0..=1.).contains(&alpha) || out.len() != self.positions.len() {
            return Err(Error::Input);
        }
        for ((p, &a), &b) in out.iter_mut().zip(&self.last).zip(&self.positions) {
            *p = lerp(a, b, alpha);
        }
        Ok(())
    }

    fn validate(&self, targets: &[Vec3], root: Pose3) -> Result<(), Error> {
        if targets.len() != self.positions.len()
            || !targets.iter().copied().all(valid_point)
            || !valid_point(root.translation)
        {
            return Err(Error::Input);
        }
        Ok(())
    }
    /// Clear momentum and both interpolation endpoints on a discontinuity.
    pub fn reset(&mut self, targets: &[Vec3], root: Pose3) -> Result<(), Error> {
        self.validate(targets, root)?;
        self.root = root;
        self.targets.copy_from_slice(targets);
        self.normals.clear();
        self.last.copy_from_slice(targets);
        self.positions.copy_from_slice(targets);
        self.velocities.fill(Vec3::ZERO);
        Ok(())
    }
    pub fn teleport(&mut self, targets: &[Vec3], root: Pose3) -> Result<(), Error> {
        self.reset(targets, root)
    }

    /// Activate in the current pose, holding it for a short pre-roll.
    /// Both display endpoints start at the settled pose.
    pub fn settle(&mut self, mut input: Step<'_>, ticks: u8) -> Result<(), Error> {
        input.previous = input.current;
        self.advance(input, Some(ticks))
    }
    /// Publish one tick. Invalid input and numerical errors leave both
    /// display endpoints, the last targets and momentum unchanged.
    pub fn step(&mut self, input: Step<'_>) -> Result<(), Error> {
        self.advance(input, None)
    }

    fn advance(&mut self, input: Step<'_>, settle: Option<u8>) -> Result<(), Error> {
        self.validate(input.targets, input.root)?;
        if !input.seconds.is_normal()
            || input.seconds <= 0.
            || !valid_point(input.gravity)
            || !valid_point(input.wind)
            || input.previous.len() != input.current.len()
            || !input
                .previous
                .iter()
                .chain(input.current)
                .all(|c| c.valid())
            || input.ground.is_some_and(|y| !y.is_finite())
        {
            return Err(Error::Input);
        }
        if self.asset.has_backstop != input.normals.is_some()
            || input.normals.is_some_and(|ns| {
                ns.len() != input.targets.len()
                    || !ns.iter().all(|n| (n.dot(*n) - 1.).abs() <= 1e-4)
            })
        {
            return Err(Error::Input);
        }
        let normals = if settle.is_some() || self.normals.is_empty() {
            input.normals.unwrap_or_default()
        } else {
            &self.normals
        };
        let w = &mut self.work;
        let (root, targets) = if settle.is_some() {
            w.x.copy_from_slice(input.targets);
            w.v.fill(Vec3::ZERO);
            (input.root, input.targets)
        } else {
            w.x.copy_from_slice(&self.positions);
            w.v.copy_from_slice(&self.velocities);
            (self.root, self.targets.as_slice())
        };
        let n = f32::from(self.settings.substeps);
        let h = input.seconds / n;
        if !(h * h).is_normal() {
            return Err(Error::Input);
        }
        let [x, y, z, r] = root.rotation.into();
        let inverse = Rotation3::from_unit_components([-x, -y, -z, r]).map_err(|_| Error::Input)?;
        let rotation = input.root.rotation.compose(inverse);
        // Empty at full inertia. Keep rigid motion under the two root controls.
        for (i, delta) in self.deformation.iter_mut().enumerate() {
            let rigid =
                input.root.translation + rotation.rotate_vector(targets[i] - root.translation);
            *delta = (input.targets[i] - rigid) * (1. - self.settings.deformation_inertia) / n;
        }
        let turn = Rotation3::IDENTITY
            .slerp(rotation, (1. - self.settings.rotation_inertia) / n)
            .map_err(|_| Error::Input)?;
        let shift = (input.root.translation - root.translation)
            * ((1. - self.settings.translation_inertia) / n);
        for _ in 0..settle.unwrap_or(1) {
            for k in 0..self.settings.substeps {
                let start = f32::from(k) / n;
                let end = f32::from(k + 1) / n;
                let pivot = lerp(root.translation, input.root.translation, start);
                for (i, &previous) in targets.iter().enumerate() {
                    let p = w.x[i];
                    w.before[i] = p;
                    if self.asset.inverse_mass[i] == 0. {
                        w.x[i] = lerp(previous, input.targets[i], end);
                        w.v[i] = (w.x[i] - p) / h;
                        w.carried[i] = p;
                    } else {
                        w.carried[i] = pivot + turn.rotate_vector(p - pivot) + shift;
                        w.v[i] = turn.rotate_vector(w.v[i]);
                    }
                    w.relative_air[i] = input.wind - w.v[i] - (w.carried[i] - p) / h;
                }
                for (i, &delta) in self.deformation.iter().enumerate() {
                    if self.asset.inverse_mass[i] != 0. {
                        w.carried[i] += delta;
                        w.relative_air[i] = w.relative_air[i] - delta / h;
                    }
                }
                w.predict(&self.asset, self.settings, input.gravity, h);
                let constraints = if let Some(follow) = &mut self.following {
                    for (i, &p) in targets.iter().enumerate() {
                        follow.pose[i] = lerp(p, input.targets[i], end);
                    }
                    follow.update(&self.asset.constraints);
                    w.solve::<true>(&follow.constraints, h);
                    &follow.constraints
                } else {
                    w.solve::<false>(&self.asset.constraints, h);
                    &self.asset.constraints
                };
                w.enforce_bounds(
                    &self.asset,
                    constraints,
                    self.settings,
                    Substep {
                        input,
                        targets,
                        normals,
                        start,
                        end,
                        h,
                    },
                );
                for (i, p) in w.x.iter().enumerate() {
                    if self.asset.inverse_mass[i] == 0. {
                        continue;
                    }
                    w.v[i] = limited((*p - w.carried[i]) / h, self.settings.max_speed);
                }
            }
        }
        if !w.x.iter().chain(&w.v).copied().all(valid_point) {
            return Err(Error::Numerical);
        }
        self.root = input.root;
        self.targets.copy_from_slice(input.targets);
        if let Some(ns) = input.normals {
            self.normals.clear();
            self.normals.extend_from_slice(ns);
        }
        if settle.is_some() {
            self.last.copy_from_slice(&w.x);
            w.v.fill(Vec3::ZERO);
        } else {
            std::mem::swap(&mut self.last, &mut self.positions);
        }
        std::mem::swap(&mut self.positions, &mut w.x);
        std::mem::swap(&mut self.velocities, &mut w.v);
        Ok(())
    }
}

impl Work {
    fn predict(&mut self, asset: &ClothAsset, settings: Settings, gravity: Vec3, h: f32) {
        // Relative air speed is sampled before applying any triangle impulse.
        // Dynamic pressure = rho/2 * v_n |v_n|, rho = 1.2 kg/m^3, Cd = 1.
        let damp = (1. + settings.damping_per_second * h).recip();
        for &[a, b, c] in &asset.triangles {
            let twice_area = (self.x[b] - self.x[a]).cross(self.x[c] - self.x[a]);
            let square = twice_area.dot(twice_area);
            if square <= 1e-20 {
                continue;
            }
            let flux = (self.relative_air[a] + self.relative_air[b] + self.relative_air[c])
                .dot(twice_area)
                / 3.;
            let impulse = twice_area * (0.1 * h * flux * flux.abs() / square);
            for i in [a, b, c] {
                self.v[i] += impulse * asset.inverse_mass[i];
            }
        }
        if asset.width > 0. {
            for i in 1..self.x.len() {
                let edge = self.x[i] - self.x[i - 1];
                let square = edge.dot(edge);
                if square <= 1e-20 {
                    continue;
                }
                let air = (self.relative_air[i] + self.relative_air[i - 1]) * 0.5;
                let normal = air - edge * (air.dot(edge) / square);
                let impulse =
                    normal * (0.3 * h * asset.width * (square * normal.dot(normal)).sqrt());
                for j in [i - 1, i] {
                    self.v[j] += impulse * asset.inverse_mass[j];
                }
            }
        }
        for (i, p) in self.x.iter_mut().enumerate() {
            if asset.inverse_mass[i] != 0. {
                *p = self.carried[i]
                    + limited((self.v[i] + gravity * h) * damp, settings.max_speed) * h;
            }
        }
    }

    fn solve<const FOLLOW: bool>(&mut self, constraints: &asset::Constraints, h: f32) {
        let inv_h2 = (h * h).recip();
        // One XPBD iteration per small step starts with zero multipliers.
        for link in &constraints.links {
            let (a, b) = (link.a, link.b);
            let (wa, wb) = (link.wa, link.wb);
            let delta = self.x[b] - self.x[a];
            let square = delta.dot(delta);
            if square <= 1e-20 {
                continue;
            }
            let distance = square.sqrt();
            let length = if FOLLOW {
                distance.clamp(link.min_length, link.length)
            } else {
                link.length
            };
            let correction =
                delta * ((1. - length / distance) / (wa + wb + link.compliance * inv_h2));
            self.x[a] += correction * wa;
            self.x[b] += correction * (-wb);
        }
        for t in &constraints.tethers {
            let pin = self.x[t.pin];
            self.x[t.end] = pin + limited(self.x[t.end] - pin, t.limit);
        }
    }

    fn enforce_bounds(
        &mut self,
        asset: &ClothAsset,
        constraints: &asset::Constraints,
        settings: Settings,
        step: Substep<'_>,
    ) {
        let Substep {
            input,
            targets,
            start,
            end,
            h,
            ..
        } = step;
        let edges = &constraints.links[constraints.stretch_start..];
        // One elastic solve. Only the hard safety bounds may need
        // reconciliation when a moving body pulls an edge taut.
        for pass in 0..=16 {
            if pass != 0 && (end != 1. || !self.overstretched(edges)) {
                break;
            }
            self.limit_strain(edges);
            let friction = if pass == 0 { settings.friction } else { 0. };
            for (i, particle) in asset.particles.iter().enumerate() {
                if particle.max_distance > 0. {
                    let target = lerp(targets[i], input.targets[i], end);
                    self.x[i] = target + limited(self.x[i] - target, particle.max_distance);
                }
            }
            if !input.current.is_empty() {
                let mut bounds = contact::Bounds::new(&self.before, &self.x);
                for (&a, &b) in input.previous.iter().zip(input.current) {
                    let sweep = contact::Sweep::new(
                        a.interpolate(b, start),
                        a.interpolate(b, end),
                        asset.radius,
                    );
                    if bounds.misses(&sweep) {
                        continue;
                    }
                    for c in &asset.contacts {
                        let point = lerp(self.x[c.a], self.x[c.b], c.t);
                        let old = || lerp(self.before[c.a], self.before[c.b], c.t);
                        if let Some(delta) = sweep.edge_correction(point, old, h * 0.6) {
                            self.x[c.a] += delta * c.wa;
                            self.x[c.b] += delta * c.wb;
                            bounds.include(self.x[c.a]);
                            bounds.include(self.x[c.b]);
                        }
                    }
                    for (i, p) in self.x.iter_mut().enumerate() {
                        if asset.inverse_mass[i] != 0. {
                            sweep.resolve(self.before[i], p, friction, h * 0.6, &mut bounds);
                        }
                    }
                }
            }
            if let Some(y) = input.ground {
                for (i, p) in self.x.iter_mut().enumerate() {
                    if asset.inverse_mass[i] == 0. {
                        continue;
                    }
                    let floor = y + asset.radius;
                    let depth = floor.min(self.before[i].y() + 0.6 * h) - p.y();
                    if depth > 0. {
                        contact::project(p, *p - self.before[i], Vec3::Y, depth, friction);
                    }
                }
            }
            if let Some(ns) = input.normals {
                self.backstops(asset, &step, ns, friction);
            }
        }
    }

    fn backstops(
        &mut self,
        asset: &ClothAsset,
        step: &Substep<'_>,
        normals: &[Vec3],
        friction: f32,
    ) {
        for (i, particle) in asset.particles.iter().enumerate() {
            let Some(limit) = particle.backstop else {
                continue;
            };
            if particle.max_distance == 0. {
                continue;
            }
            let normal = |t| {
                let n = lerp(step.normals[i], normals[i], t);
                let square = n.dot(n);
                if square > 1e-12 {
                    n / square.sqrt()
                } else {
                    normals[i]
                }
            };
            let target = |t| lerp(step.targets[i], step.input.targets[i], t);
            let n = normal(step.end);
            let origin = target(step.end) - n * limit;
            let p = &mut self.x[i];
            let depth = (origin - *p).dot(n);
            if depth > 0. {
                // Coulomb friction uses slip relative to the moving plane, including
                // the motion of the depth offset as the normal turns.
                let old = target(step.start) - normal(step.start) * limit;
                let slip = (*p - origin) - (self.before[i] - old);
                contact::project(p, slip, n, depth, friction);
            }
        }
    }

    fn overstretched(&self, edges: &[asset::Link]) -> bool {
        edges.iter().any(|e| {
            let max = e.length * 1.028;
            self.x[e.a].distance_squared(self.x[e.b]) > max * max
        })
    }
    fn limit_strain(&mut self, edges: &[asset::Link]) {
        // Unilateral strain limiter, attachment to hem. Leave slack edges alone.
        for _ in 0..3 {
            let mut active = false;
            for l in edges {
                let (a, b) = (l.a, l.b);
                let d = self.x[b] - self.x[a];
                let max = l.length * 1.015;
                if d.dot(d) > max * max {
                    let split = if l.wa == 0. { 0. } else { 0.3 };
                    let excess = d - limited(d, max);
                    self.x[a] += excess * split;
                    self.x[b] += excess * (split - 1.);
                    active = true;
                }
            }
            if !active {
                break;
            }
        }
    }
}
