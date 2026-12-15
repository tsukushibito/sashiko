//! Support-relative foot planting. One update per fixed tick on a fresh model pose.
use super::{AnimationError, LegIk, MotionRig, PoseWorkspace, Skeleton};
use crate::math::{Pose3, Rotation3, Vec3};
use glam::{Mat4, Quat, Vec3 as V};
use sashiko_animation::{AnimationError::Invalid, ModelLayer};
use std::sync::Arc;

/// Three consecutive joints, optionally followed by a hock or paw. `tip`
/// can be the third joint. The sole is `clearance` metres below the tip in bind.
#[derive(Clone, Copy)]
pub struct LegChain {
    pub joints: [usize; 3],
    pub tip: usize,
    pub clearance: f32,
    /// Preferred model-space bend direction if the sampled leg is straight.
    pub bend: Vec3,
}

impl LegChain {
    /// For a Y-up rig whose rest feet stand on the Y=0 plane.
    pub fn from_chain(
        rig: &MotionRig,
        chain: &[usize],
        bend: Vec3,
    ) -> Result<Self, AnimationError> {
        let (&joints, _) = chain.split_first_chunk::<3>().ok_or(Invalid("short leg"))?;
        let tip = *chain.last().unwrap();
        let clearance = rig.bind_matrix(tip).ok_or(Invalid("unknown foot joint"))?[3][1];
        Ok(Self {
            joints,
            tip,
            clearance,
            bend,
        })
    }
}

#[derive(Clone, Copy)]
pub struct PlantSettings {
    pub pelvis: usize,
    pub max_shift: f32,
    pub max_tilt: f32,
    pub max_lock_distance: f32,
    pub release_ticks: u16,
}

/// A query result in world space. The identifier must distinguish generations
/// so replacing a collider cannot silently reattach a previous anchor.
#[derive(Clone, Copy)]
pub struct FootSupport<K> {
    pub id: K,
    pub pose: Pose3,
    pub point: Vec3,
    pub normal: Vec3,
}

/// A flat sole can lock to a surface. During heel strike and toe-off the
/// animated foot must still roll and travel relative to that surface.
#[derive(Clone, Copy)]
pub enum FootTarget<K> {
    Plant(FootSupport<K>),
    /// Rotate the animated foot about a world-space support point, then
    /// move it along world Y in metres. This does not request a pelvis shift.
    Roll {
        pivot: Vec3,
        rotation: Rotation3,
        height: f32,
    },
}

#[cfg(feature = "physics")]
impl FootSupport<crate::physics::ColliderId> {
    pub fn cast(
        world: &crate::physics::PhysicsWorld,
        sole: Vec3,
        above: f32,
        below: f32,
    ) -> Option<Self> {
        let hit = world.ray(
            sole + Vec3::Y * above,
            -Vec3::Y * (above + below),
            crate::physics::Bodies::Fixed,
        )?;
        if hit.normal.y() < 0.6 {
            return None;
        }
        Some(Self {
            id: hit.collider,
            pose: world.pose(hit.collider.body()).ok()?,
            point: hit.point,
            normal: hit.normal,
        })
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct PlantedFoot {
    pub sole: Vec3,
    pub target: Option<Vec3>,
    pub limited: bool,
    pub weight: f32,
}

#[derive(Clone, Copy)]
struct Frame {
    p: V,
    r: Quat,
}
impl Frame {
    fn new(pose: Pose3) -> Self {
        Self {
            p: v(pose.translation),
            r: Quat::from_array(pose.rotation.into()),
        }
    }
    fn point(self, p: V) -> V {
        self.p + self.r * p
    }
    fn local(self, p: V) -> V {
        self.r.conjugate() * (p - self.p)
    }
    fn pivot(from: V, to: V, r: Quat) -> Self {
        Self {
            p: to - r * from,
            r,
        }
    }
    fn write(self, layer: &mut ModelLayer, slot: usize) -> Result<(), AnimationError> {
        layer.set(slot, self.p.into(), self.r.into())
    }
}

fn v(a: Vec3) -> V {
    V::from_array(a.to_array())
}
fn vec3(a: V) -> Vec3 {
    Vec3::from_array(a.to_array())
}
fn pos(matrix: Mat4) -> V {
    matrix.w_axis.truncate()
}

struct Anchor<K> {
    id: K,
    point: V,
    rotation: Quat,
}

struct Leg<K> {
    chain: LegChain,
    sole: V,
    rest_rotation: Quat,
    anchor: Option<Anchor<K>>,
    lift: u16,
    roll: Option<Frame>,
    // Cached correction fades after lift-off. Never chase a stale body.
    offset: V,
    turn: Quat,
    result: PlantedFoot,
    sampled: [V; 4],
}

pub struct FootPlacement<K> {
    rig: Arc<Skeleton>,
    layer: ModelLayer,
    legs: Box<[Leg<K>]>,
    settings: PlantSettings,
    shift: f32,
    tilt: Quat,
}

impl<K: Copy + Eq> FootPlacement<K> {
    pub fn new(
        rig: &MotionRig,
        settings: PlantSettings,
        chains: &[LegChain],
    ) -> Result<Self, AnimationError> {
        if chains.is_empty()
            || !settings.max_shift.is_finite()
            || settings.max_shift < 0.
            || !(0.0..=std::f32::consts::FRAC_PI_2).contains(&settings.max_tilt)
            || !settings.max_lock_distance.is_finite()
            || settings.max_lock_distance <= 0.
        {
            return Err(Invalid("invalid foot placement settings"));
        }
        let parents = rig.skeleton().parents();
        let descendant = |mut j, parent| loop {
            if j == parent {
                return true;
            }
            let Some(&Some(p)) = parents.get(j) else {
                return false;
            };
            j = p;
        };
        let bind = |j| {
            rig.bind_matrix(j)
                .map(|b| Mat4::from_cols_array_2d(&b))
                .ok_or(Invalid("unknown foot joint"))
        };
        let mut roots = vec![settings.pelvis];
        let mut legs = Vec::with_capacity(chains.len());
        for &chain in chains {
            let [hip, knee, end] = chain.joints;
            if !descendant(hip, settings.pelvis)
                || parents.get(knee) != Some(&Some(hip))
                || parents.get(end) != Some(&Some(knee))
                || !descendant(chain.tip, end)
                || !chain.clearance.is_finite()
                || chain.clearance < 0.
                || v(chain.bend).try_normalize().is_none()
                || chains
                    .iter()
                    .any(|other| other.joints[0] != hip && descendant(hip, other.joints[0]))
            {
                return Err(Invalid("invalid or overlapping leg chain"));
            }
            let ankle = bind(end)?;
            let sole = ankle
                .inverse()
                .transform_point3(pos(bind(chain.tip)?) - V::Y * chain.clearance);
            let rest_rotation = ankle.to_scale_rotation_translation().1.normalize();
            if !sole.is_finite() || !rest_rotation.is_normalized() {
                return Err(Invalid("invalid ankle transform"));
            }
            roots.extend(chain.joints);
            legs.push(Leg {
                chain,
                sole,
                rest_rotation,
                anchor: None,
                lift: 0,
                roll: None,
                offset: V::ZERO,
                turn: Quat::IDENTITY,
                result: PlantedFoot::default(),
                sampled: [V::ZERO; 4],
            });
        }
        Ok(Self {
            rig: rig.skeleton().clone(),
            layer: ModelLayer::new(rig.skeleton(), &roots)?,
            legs: legs.into_boxed_slice(),
            settings,
            shift: 0.,
            tilt: Quat::IDENTITY,
        })
    }

    pub fn feet(&self) -> impl ExactSizeIterator<Item = PlantedFoot> + '_ {
        self.legs.iter().map(|l| l.result)
    }

    pub fn pelvis_shift(&self) -> f32 {
        self.shift
    }
    pub fn body_tilt(&self) -> f32 {
        self.tilt.angle_between(Quat::IDENTITY)
    }

    pub fn reset(&mut self) {
        self.shift = 0.;
        self.tilt = Quat::IDENTITY;
        for leg in &mut self.legs {
            leg.anchor = None;
            leg.lift = 0;
            leg.roll = None;
            leg.offset = V::ZERO;
            leg.turn = Quat::IDENTITY;
            leg.result = PlantedFoot::default();
        }
    }

    /// `probe` receives the animated world sole and leg index. Return None
    /// during swing, flight or lost support. Re-evaluate the base pose before
    /// the next tick. Rendering may reuse the result any number of times.
    pub fn advance(
        &mut self,
        pose: &mut PoseWorkspace,
        actor: Pose3,
        mut probe: impl FnMut(usize, Vec3) -> Option<FootTarget<K>>,
    ) -> Result<(), AnimationError> {
        if !Arc::ptr_eq(&self.rig, pose.skeleton()) || !v(actor.translation).is_finite() {
            return Err(Invalid("foot placement actor or skeleton differs"));
        }
        let actor = Frame::new(actor);
        let settings = self.settings;
        let joint = |j| {
            pose.joint(j)
                .map(|m| Mat4::from_cols_array_2d(&m))
                .ok_or(Invalid("missing leg joint"))
        };
        let pelvis = pos(joint(settings.pelvis)?);
        // Resolve the full set before changing any anchors: a subset pose
        // missing the last leg must not advance the first one's lock.
        for leg in &mut self.legs {
            let [a, b, c] = leg.chain.joints;
            let end = joint(c)?;
            leg.sampled = [
                pos(joint(a)?),
                pos(joint(b)?),
                pos(end),
                end.transform_point3(leg.sole),
            ];
        }
        let mut normals = V::ZERO;
        let mut support = SupportPitch::default();
        for (i, leg) in self.legs.iter_mut().enumerate() {
            let end = joint(leg.chain.joints[2])?;
            let sole = leg.sampled[3];
            let world = actor.point(sole);
            leg.roll = None;
            let hit = match probe(i, vec3(world)) {
                Some(FootTarget::Plant(hit)) => Some(hit),
                Some(FootTarget::Roll {
                    pivot,
                    rotation,
                    height,
                }) if height.is_finite()
                    && v(pivot).distance(world) <= settings.max_lock_distance =>
                {
                    let from = actor.local(v(pivot));
                    let dy = height.clamp(-settings.max_lock_distance, settings.max_lock_distance);
                    let r = actor.r.conjugate() * Quat::from_array(rotation.into()) * actor.r;
                    leg.roll = Some(Frame::pivot(
                        from,
                        from + actor.r.conjugate() * V::Y * dy,
                        r.normalize(),
                    ));
                    None
                }
                _ => None,
            };
            let normal = leg.update_anchor(actor, world, end, hit, settings);
            if let Some(n) = normal {
                normals += n;
                if self.settings.max_tilt > 0.
                    && let Some(target) = leg.result.target
                {
                    support.add(actor.local(v(target)));
                }
            }
        }
        let mut tilt = Quat::IDENTITY;
        if settings.max_tilt > 0.
            && let Some(up) = support.up(normals)
        {
            let requested = Quat::from_rotation_arc(V::Y, up);
            let angle = requested.angle_between(Quat::IDENTITY);
            tilt = if angle > settings.max_tilt {
                Quat::IDENTITY.slerp(requested, settings.max_tilt / angle)
            } else {
                requested
            };
        }
        self.tilt = self.tilt.slerp(tilt, 0.35).normalize();
        // Limit extension after tilt. Recover height gradually on a rising surface.
        let mut sink = 0_f32;
        for leg in self.legs.iter().filter(|l| l.anchor.is_some()) {
            let [hip, knee, ankle, _] = leg.sampled;
            let reach = hip.distance(knee) + knee.distance(ankle);
            let d = ankle + leg.offset - (pelvis + self.tilt * (hip - pelvis));
            let extent = (reach * reach - d.x * d.x - d.z * d.z).max(0.).sqrt();
            sink = sink.min(d.y + extent - 0.0005);
        }
        self.shift = (self.shift + 0.015).min(sink).max(-settings.max_shift);
        let body = Frame::pivot(pelvis, pelvis + V::Y * self.shift, self.tilt);
        body.write(&mut self.layer, 0)?;
        for (i, leg) in self.legs.iter_mut().enumerate() {
            let [hip, knee, ankle, sole] = leg.sampled;
            let slot = 1 + i * 3;
            let mut result = [body; 3];
            if leg.result.weight > 0. || leg.roll.is_some() {
                if let Some(solved) = leg.solve(body, hip, knee, ankle) {
                    result = solved;
                } else {
                    leg.result.limited = true;
                }
            }
            leg.result.sole = vec3(actor.point(result[2].point(sole)));
            for (j, delta) in result.into_iter().enumerate() {
                delta.write(&mut self.layer, slot + j)?;
            }
        }
        self.layer.apply(pose)
    }
}

// Local front-to-back regression also detects stairs where each tread has
// an upright normal. Small longitudinal spans use surface normals alone.
#[derive(Default)]
struct SupportPitch {
    count: f32,
    center: V,
    covariance: f32,
    variance: f32,
}
impl SupportPitch {
    fn add(&mut self, p: V) {
        self.count += 1.;
        let delta = p - self.center;
        self.center += delta / self.count;
        self.covariance += delta.z * (p.y - self.center.y);
        self.variance += delta.z * (p.z - self.center.z);
    }
    fn up(&self, normals: V) -> Option<V> {
        let mut n = normals.try_normalize()?;
        if self.variance > 0.05 {
            n.z = -n.y * self.covariance / self.variance;
        }
        n.try_normalize()
    }
}

impl<K: Copy + Eq> Leg<K> {
    fn update_anchor(
        &mut self,
        actor: Frame,
        sole: V,
        end: Mat4,
        support: Option<FootSupport<K>>,
        settings: PlantSettings,
    ) -> Option<V> {
        self.result.target = None;
        self.result.limited = false;
        if let Some(hit) = support
            && let Some(n) = v(hit.normal).try_normalize()
            && n.y > 0.
            && v(hit.point).is_finite()
            && v(hit.pose.translation).is_finite()
        {
            let surface = Frame::new(hit.pose);
            let local_normal = actor.r.conjugate() * n;
            let lock = self.anchor.get_or_insert_with(|| Anchor {
                id: hit.id,
                point: surface.local(v(hit.point)),
                rotation: (surface.r.conjugate()
                    * actor.r
                    * Quat::from_rotation_arc(V::Y, local_normal)
                    * self.rest_rotation)
                    .normalize(),
            });
            let point = surface.point(lock.point);
            if lock.id == hit.id
                && point.distance_squared(sole) <= settings.max_lock_distance.powi(2)
            {
                let current = end.to_scale_rotation_translation().1.normalize();
                self.turn = (actor.r.conjugate() * surface.r * lock.rotation * current.conjugate())
                    .normalize();
                self.offset =
                    actor.local(point) - pos(end) - self.turn * end.transform_vector3(self.sole);
                self.lift = settings.release_ticks;
                self.result.target = Some(vec3(point));
                self.result.weight = 1.;
                return Some(local_normal);
            }
        }
        self.anchor = None;
        self.lift = self.lift.saturating_sub(1);
        self.result.weight = f32::from(self.lift) / f32::from(settings.release_ticks.max(1));
        None
    }

    fn solve(&mut self, body: Frame, hip: V, knee: V, ankle: V) -> Option<[Frame; 3]> {
        let w = self.result.weight;
        let a = body.point(hip);
        let free = self.roll.unwrap_or(body);
        let goal = free.point(ankle).lerp(ankle + self.offset, w);
        let leg = LegIk::new(hip.distance(knee), knee.distance(ankle)).ok()?;
        let axis = (goal - a).try_normalize()?;
        let pole = v(self.chain.bend);
        let sample = body.r * (knee - hip);
        let side = sample - axis * sample.dot(axis);
        let bend = if side.length_squared() > 1e-5 && side.dot(pole) > 0. {
            side
        } else {
            pole
        };
        let result = leg.solve(vec3(a), vec3(goal), vec3(bend))?;
        self.result.limited = result.limited;
        let b = v(result.knee);
        let c = v(result.ankle);
        let arc = |from: V, to: V| {
            Some(Quat::from_rotation_arc(from.try_normalize()?, to.try_normalize()?).normalize())
        };
        Some([
            Frame::pivot(hip, a, arc(knee - hip, b - a)?),
            Frame::pivot(knee, b, arc(ankle - knee, c - b)?),
            Frame::pivot(ankle, c, free.r.slerp(self.turn, w).normalize()),
        ])
    }
}
