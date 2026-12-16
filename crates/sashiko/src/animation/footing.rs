//! Terrain probes for a rolling humanoid foot. Coordinates are in metres,
//! +Y up, +Z toward the toes in bind. The step response is tuned for
//! adult-sized feet at 60 Hz. The game supplies the gait and intended
//! landings. The solver keeps track of collider-relative anchors separately.
use super::{
    AnimationError, BindPose, PoseWorkspace, Skeleton,
    character::{FootContact, FootSupport, FootTarget, SoleBounds},
};
use crate::{
    math::{Pose3, Rotation3, Vec3},
    physics::{Bodies, ColliderId, PhysicsWorld},
};
use std::sync::Arc;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Cast vertically against fixed colliders and return a walkable support.
/// Distances are measured above and below the sole in metres.
pub fn probe(
    world: &PhysicsWorld,
    sole: Vec3,
    above: f32,
    below: f32,
) -> Option<FootSupport<ColliderId>> {
    let hit = world.ray(
        sole + Vec3::Y * above,
        -Vec3::Y * (above + below),
        Bodies::Fixed,
    )?;
    if hit.normal.y() < 0.6 {
        return None;
    }
    Some(FootSupport {
        id: hit.collider,
        pose: world.pose(hit.collider.body()).ok()?,
        point: hit.point,
        normal: hit.normal,
    })
}

/// Depth in metres for anticipatory hip flexion over a step, excluding ramps.
/// Supply horizontal velocity in m/s and its magnitude. Projecting the
/// leading surface back to the body excludes a continuous slope.
pub fn drop_ahead(world: &PhysicsWorld, body: Vec3, travel: Vec3, speed: f32) -> f32 {
    if speed <= 0. {
        return 0.;
    }
    let lead = body + travel * (0.43_f32.min(0.58 / speed));
    let Some(hit) = probe(world, lead, 0.30, 0.40) else {
        return 0.;
    };
    let depth = -height(hit, body) - 0.025;
    if (0.025..0.36).contains(&depth) {
        depth
    } else {
        0.
    }
}

/// Immutable forefoot geometry, bound once at load time.
pub struct FootShape {
    rig: Arc<Skeleton>,
    toe: usize,
    toe_height: f32,
    length: f32,
    half_width: f32,
}

impl FootShape {
    /// The toe joint is at the ball. Length extends from the ball to the tip.
    pub fn new(
        rig: &BindPose,
        toe: usize,
        length: f32,
        half_width: f32,
    ) -> Result<Self, AnimationError> {
        if ![length, half_width]
            .iter()
            .all(|&v| v.is_finite() && v > 0.)
        {
            return Err(AnimationError::Invalid("invalid shoe dimensions"));
        }
        let toe_height = rig
            .joint(toe)
            .ok_or(AnimationError::Invalid("missing toe joint"))?[3][1];
        Ok(Self {
            rig: rig.skeleton().clone(),
            toe,
            toe_height,
            length,
            half_width,
        })
    }
    pub fn toe(&self) -> usize {
        self.toe
    }
    pub fn toe_height(&self) -> f32 {
        self.toe_height
    }

    /// Sample before applying IK. Missing joints or a different rig yield
    /// no target. By default only penetration is corrected, including in flight.
    pub fn sample(&self, pose: &PoseWorkspace, frame: Pose3) -> Option<Footbase> {
        if !Arc::ptr_eq(&self.rig, pose.skeleton()) {
            return None;
        }
        let toe = pose.joint(self.toe)?;
        let column = |i: usize| {
            let [x, y, z, _] = toe[i];
            Vec3::new(x, y, z)
        };
        let ball = frame.transform_point(column(3) - column(1) * self.toe_height);
        Some(Footbase {
            ball,
            body: frame.translation,
            tip: ball + frame.transform_vector(column(2)) * self.length,
            width: frame.transform_vector(column(0)) * self.half_width,
            flex: 0.,
            stride: Vec3::ZERO,
            travel: Vec3::ZERO,
            supported: false,
            bearing: false,
            rest: None,
            weight: 0.,
            grip: 0.,
            balance: 0.,
            align: 0.,
            lower: 0.,
            approach: 0.,
            clearance: 0.,
        })
    }
}

/// Optional world-space landing on a specific tread. Rechecked on each tick.
#[derive(Clone, Copy)]
pub struct FootGoal {
    pub point: Vec3,
    pub surface: ColliderId,
    pub weight: f32,
    pub swing: bool,
}

/// At the end of a stride the two feet can settle on different treads.
#[derive(Clone, Copy)]
pub struct Rest {
    /// Ticks since travel stopped.
    pub elapsed: u8,
    /// True for the rear foot at the beginning of this stance.
    pub trailing: bool,
    /// Flat-foot heading in radians relative to the bind pose.
    pub yaw: f32,
}

/// Current shoe in world space plus contact parameters. Weights are in
/// `[0, 1]`. Build with [FootShape::sample] and set only the active channels.
pub struct Footbase {
    ball: Vec3,
    body: Vec3,
    /// Desired knee compression (metres).
    pub flex: f32,
    tip: Vec3,
    width: Vec3,
    /// Extra world-space stride offset in metres.
    pub stride: Vec3,
    /// Unit ground travel direction, or zero at rest.
    pub travel: Vec3,
    /// Enable contact and ledge tracking.
    pub supported: bool,
    /// True during the load-bearing phase of the stride.
    pub bearing: bool,
    /// Stance when stopping, or none during travel.
    pub rest: Option<Rest>,
    /// Strength of the positional lock.
    pub weight: f32,
    /// Resist sliding before or after full contact.
    pub grip: f32,
    /// Roll pivot from heel (0) to ball (1).
    pub balance: f32,
    /// Rotation toward the surface normal.
    pub align: f32,
    /// Fraction of the downward correction.
    pub lower: f32,
    /// Allow extra reach on slopes and steps.
    pub approach: f32,
    /// Additional swing clearance in metres.
    pub clearance: f32,
}

impl Footbase {
    /// Simple flat stance for clients with a single contact curve. Use
    /// separate channels for heel strike, toe push-off or a planned step.
    pub fn plant(mut self, weight: f32) -> Self {
        let weight = weight.clamp(0., 1.);
        self.supported = true;
        self.bearing = weight >= 0.5;
        self.weight = weight;
        self.align = weight;
        self.lower = weight;
        self
    }
}

type Surface = FootSupport<ColliderId>;

fn height(surface: Surface, point: Vec3) -> f32 {
    (surface.point - point).dot(surface.normal) / surface.normal.y()
}

// The probes use the actual animated shoe. Project across triangle seams,
// but never join the top and bottom of a step into an imaginary ramp.
/// One per foot. Reset to default after a teleport.
#[derive(Default, Clone, Copy)]
pub struct FootTrack {
    previous: Option<Vec3>,
    placed: Option<Vec3>,
    advance: Vec3,
    crossing: bool,
    transfer: f32,
    floor: Option<f32>,
}

fn cast(world: &PhysicsWorld, point: Vec3) -> Option<Surface> {
    // Keep the lower tread in range even at the apex of a swing above
    // a high step. Losing it here would discard the ongoing correction.
    probe(world, point, 0.40, 0.80)
}

fn continuous(a: Surface, b: Surface) -> bool {
    let span = b.point - a.point;
    let (u, v) = (span.dot(a.normal), span.dot(b.normal));
    u.abs() < 0.012 || v.abs() < 0.012 || u * v < 0.
}

// The continuous case uses a fitted contact plane. A footprint crossing
// a ledge keeps both tread heights until we have checked the riser.
struct Terrain {
    ground: Surface,
    low: Surface,
    high: Surface,
}

impl Terrain {
    fn sample(
        world: &PhysicsWorld,
        sole: Vec3,
        probes: [Vec3; 8],
        foot: &Footbase,
    ) -> Option<Self> {
        let [heel, toe, ..] = probes;
        let rear = cast(world, heel).or_else(|| cast(world, sole))?;
        let mut ground = rear;
        let mut crown = 0_f32;
        let front = cast(world, toe);
        if let Some(front) = front
            && ground.id == front.id
            && continuous(ground, front)
        {
            let span = front.point - ground.point;
            let axis = Vec3::new(span.x(), 0., span.z());
            let length_sq = axis.dot(axis);
            if length_sq > 0.001 {
                let n = ground.normal;
                let slope = (n - axis * (span.dot(n) / length_sq)).normalize_or_zero();
                if slope.y() >= 0.6 {
                    ground.normal = slope;
                    // Where the two supporting tangents meet, the ridge
                    // can be higher than both the chord and the mid-sole
                    // probe. Verify the crest on the actual surface.
                    let a = height(rear, front.point);
                    let b = height(front, rear.point);
                    if a > 0.01
                        && b > 0.01
                        && let Some(peak) = cast(world, heel + (toe - heel) * (b / (a + b)))
                    {
                        crown = crown.max(-height(ground, peak.point));
                    }
                }
            }
        }
        let mut low = rear;
        let mut high = rear;
        let center = sole + (toe - sole) * 0.45;
        for hit in front.into_iter().chain(
            probes
                .into_iter()
                .skip(2)
                .chain([sole, center])
                .filter_map(|p| cast(world, p)),
        ) {
            if continuous(rear, hit) {
                // A plane through heel and toe cuts through a convex crest.
                // Translate it until it clears the entire sampled footprint.
                crown = crown.max(-height(ground, hit.point));
            } else {
                if height(low, hit.point) > 0.02 {
                    low = hit;
                }
                if height(high, hit.point) < -0.02 {
                    high = hit;
                }
            }
        }
        ground.point += Vec3::Y * (crown * smooth((crown - 0.008) / 0.005));
        // A short tread can have another riser on either side. Once
        // the footprint straddles one, never combine it with the next.
        if high.point == low.point && (foot.travel != Vec3::ZERO || foot.rest.is_some()) {
            let [_, _, back, front, ..] = probes;
            let lookahead = if foot.rest.is_some() {
                // The capsule has stopped but the shoe is still gathering.
                // Start making room for the two margins in tread() before
                // the toe reaches the riser. Keep the same guard behind.
                let guard = (front - back).normalize_or_zero() * 0.065;
                [front + guard, back - guard]
            } else {
                [sole + foot.travel * 0.53, sole - foot.travel * 0.25]
            };
            for sample in lookahead {
                if let Some(hit) = cast(world, sample)
                    && height(ground, hit.point) < -0.025
                    && !continuous(rear, hit)
                {
                    high = hit;
                    break;
                }
            }
        }
        Some(Self { ground, low, high })
    }
}

impl FootTrack {
    /// Feed back the actual sole after IK when using releasable pins on
    /// steps. The sampled shoe can be a full stride ahead of this point.
    pub fn placed(&mut self, sole: Vec3) {
        self.placed = Some(sole);
    }

    fn tread(
        &mut self,
        world: &PhysicsWorld,
        terrain: Terrain,
        sole: Vec3,
        probes: [Vec3; 8],
        velocity: Vec3,
        foot: &Footbase,
    ) -> (Surface, Vec3) {
        let Terrain {
            mut ground,
            low,
            high,
        } = terrain;
        // Maximum change in tread correction, metres per 60 Hz tick.
        const TRAVEL: f32 = 0.045;
        let rise = high.point.y() - low.point.y();
        if !(0.025..0.38).contains(&rise) {
            // Fade the residual offset even after the edge leaves the probes.
            let length = self.advance.length();
            let decay = (length - TRAVEL).max(0.) / length.max(TRAVEL);
            self.crossing = foot.rest.is_some() && decay > 0.;
            return (ground, self.advance * decay);
        }
        let origin = low.point + Vec3::Y * (0.5 * rise);
        let span = high.point - low.point - Vec3::Y * rise;
        let Some(edge) = world
            .ray(origin, span, Bodies::Fixed)
            .filter(|edge| edge.normal.y().abs() < 0.35 && foot.supported)
        else {
            return (high, Vec3::ZERO);
        };
        let mut desired = 0.;
        let inward = Vec3::new(-edge.normal.x(), 0., -edge.normal.z()).normalize_or_zero();
        let along = (sole - edge.point).dot(inward);
        let reach = probes
            .into_iter()
            .map(|p| (p - sole).dot(inward))
            .fold(0., f32::max);
        // Keep the support foot on its tread. A moving boot can
        // start climbing before the toe reaches the wall, but a
        // boot that comes to rest short of the edge must settle.
        let margin = along + reach + 0.025;
        let standing = foot.rest.is_some();
        let forward = (foot.tip - foot.ball).normalize_or_zero().dot(inward);
        let ascending = if let Some(rest) = foot.rest {
            // Use the settled capsule to choose the tread. The idle clip
            // can still swing the toe back and forth across the lip.
            // A capsule can balance on the lip with its centre still well
            // behind the wall. Keep a trailing support below in that case;
            // putting both feet on top would leave the mass behind the heels.
            let behind = (edge.point - foot.body).dot(inward);
            let split = rest.trailing && forward > 0.45 && behind > 0.07;
            !split && foot.body.y() >= low.point.y() + rise * 0.5
        } else {
            foot.travel.dot(inward) > 0.
        };
        let approach = velocity.dot(inward).max(0.);
        let previous = self.advance.dot(inward);
        let threshold = 0.085;
        let crossing = margin + previous.max(0.) > -threshold;
        let on_lower = self.floor.is_some_and(|y| y < low.point.y() + 0.4 * rise);
        let mut lift = if standing && !ascending {
            desired = -(margin + 0.025).max(0.);
            0.
        } else if ascending && foot.bearing && on_lower && margin < 0.09 {
            // A slowing capsule brings the swing foot back towards
            // the body. Keep the loaded shoe on the lower tread.
            desired = -(margin + 0.045).max(0.);
            0.
        } else if ascending && crossing {
            // Facing downhill, leave room for the ball of the foot too.
            let room = if standing && forward < -0.45 {
                0.12
            } else {
                0.025
            };
            desired = (room - along).clamp(0., 0.21);
            1.
        } else if ascending {
            let lead = (approach * 4.).clamp(0.001, 0.08);
            smooth(1. + (margin + threshold) / lead)
        } else {
            // On descent, leave room for the heel on the lower
            // tread. Otherwise it can hang a whole step above the
            // floor because a single rear probe still sees the lip.
            if along < -0.035 && margin < 0.085 {
                desired = -(margin + 0.055).clamp(0., 0.14);
                0.
            } else {
                desired = (0.075 - along).clamp(0., 0.12);
                1.
            }
        };
        // Move over the lip only after the sole has cleared it. Likewise,
        // keep the floor high during descent until the heel has crossed.
        let mut reach_offset = desired.clamp(previous - TRAVEL, previous + TRAVEL);
        if ascending {
            if let Some(floor) = self.floor {
                let height = (floor - low.point.y() + TRAVEL).max(0.);
                lift = lift.min(height / rise);
            }
            if lift < 1. {
                reach_offset = reach_offset.min(-margin - 0.015);
            }
        } else if margin + reach_offset > -0.012 {
            lift = 1.;
        }
        let offset = inward * reach_offset;
        self.crossing = (lift > 0. && (lift < 1. || margin + reach_offset < 0.025))
            || (standing && (desired - reach_offset).abs() > 0.002);
        if lift < 1. {
            ground = low;
            ground.point += Vec3::Y * (lift * rise);
        } else {
            ground = high;
        }
        (ground, offset)
    }

    fn surface(
        &mut self,
        world: &PhysicsWorld,
        sole: Vec3,
        probes: [Vec3; 8],
        foot: &Footbase,
    ) -> Option<(Surface, Vec3)> {
        let terrain = Terrain::sample(world, sole, probes, foot)?;
        let velocity = self.previous.map_or(Vec3::ZERO, |last| sole - last);
        self.previous = Some(sole);
        self.crossing = false;
        let (mut ground, offset) = self.tread(world, terrain, sole, probes, velocity, foot);
        // When braking or reversing on the lip, the previous horizontal
        // correction may still put the toe over the upper tread even when
        // the authored footprint has cleared it.
        let previous = self.placed.take();
        if self
            .floor
            .is_some_and(|floor| floor > sole.y() + height(ground, sole) + 0.025)
        {
            // While releasing a pin, the corrected shoe can lag the stride
            // even after the edge correction itself has faded to zero.
            for shift in [Some(offset), previous.map(|v| v - sole)]
                .into_iter()
                .flatten()
            {
                if shift != Vec3::ZERO {
                    for p in probes {
                        if let Some(hit) = cast(world, p + shift)
                            && !continuous(ground, hit)
                            && height(ground, hit.point) < -0.025
                        {
                            ground = hit;
                            self.crossing = true;
                            break;
                        }
                    }
                }
            }
        }
        // Ease a drop over the edge independently of normal downhill travel.
        self.advance = offset;
        let y = sole.y() + height(ground, sole);
        let downhill = (velocity - Vec3::Y * velocity.y()).dot(ground.normal) / ground.normal.y();
        let floor = self
            .floor
            .map_or(y, |prev| y.max(prev - downhill.max(0.) - 0.030));
        self.crossing |= floor > y + 0.002;
        self.floor = Some(floor);
        ground.point += Vec3::Y * (floor - y);
        Some((ground, offset))
    }
}

impl FootGoal {
    fn support(&self, world: &PhysicsWorld, ground: Surface, transfer: f32) -> Option<Surface> {
        if ground.id == self.surface && (ground.point.y() - self.point.y() - 0.0045).abs() < 0.009 {
            return Some(ground);
        }
        // A planted boot can stay behind as the sampled toe reaches
        // the next riser. Recheck the actual pinned tread in that case.
        if transfer == 1. && self.weight >= 1. {
            return cast(world, self.point)
                .filter(|h| h.id == self.surface && (h.point.y() - self.point.y()).abs() < 0.009);
        }
        None
    }
}

impl Footbase {
    /// Call from the [super::character::FootPlacement::advance] probe with the supplied
    /// world-space sole. A failed probe discards stale edge history.
    pub fn target(
        &self,
        sole: Vec3,
        world: &PhysicsWorld,
        track: &mut FootTrack,
        placement: Option<FootGoal>,
    ) -> Option<FootTarget<ColliderId>> {
        if !self.supported {
            // A jump or dodge may change direction away from the last step.
            // Only the footprint itself can raise the shoe during flight.
            *track = FootTrack::default();
        }
        let heel = sole + (sole - self.ball) * 0.4;
        let rear = sole + (sole - self.ball) * 0.52;
        let toe = self.tip + (self.tip - self.ball) * 0.12;
        let pad = self.ball + (self.tip - self.ball) * 0.35;
        let mut stride = self.stride;
        if let Some(last) = track.previous {
            let change = last - (sole + stride);
            let slide = Vec3::new(change.x(), 0., change.z());
            stride += slide * (self.grip * (0.19 / slide.length().max(0.19)));
        }
        let probes = [
            heel,
            self.tip,
            rear,
            toe,
            pad + self.width * 1.18,
            pad - self.width * 1.18,
            sole + self.width * 0.8,
            sole - self.width * 0.8,
        ]
        .map(|p| p + stride);
        let Some((mut ground, step_offset)) = track.surface(world, sole + stride, probes, self)
        else {
            *track = FootTrack::default();
            return None;
        };
        stride += step_offset;
        let n = ground.normal;
        let pivot = heel + (self.ball - heel) * self.balance;
        let axis = Vec3::Y.cross(n);
        let tilt = Rotation3::from_unnormalized([axis.x(), axis.y(), axis.z(), 1. + n.y()]).ok()?;
        let rotation = Rotation3::IDENTITY.slerp(tilt, self.align).ok()?;
        let gap = |p: Vec3| height(ground, pivot + stride + rotation.rotate_vector(p - pivot));
        let side = rotation.rotate_vector(self.width).dot(n).abs() / n.y();
        let lift = (gap(heel) + 0.002)
            .max(gap(sole) + 0.004)
            .max(gap(self.ball) + 0.006)
            .max(gap(self.tip) + 0.006)
            .max(gap(rear))
            .max(gap(toe) + 0.002)
            + side
            + self.clearance;
        let grade = n.x().hypot(n.z()) / n.y();
        // As the capsule steps up or down, there may still be a foot on
        // the lower tread. Keep lowering it through the weight transfer,
        // including the latter half of a sideways or backwards stance.
        let drop = smooth((-height(ground, self.body) - 0.015) / 0.05);
        let approach = drop.max(smooth((grade - 0.12) / 0.15)) * self.approach;
        let mut dy = lift.max(0.) + lift.clamp(-0.25, 0.) * self.lower.max(approach);
        let planted = sole + stride;
        ground.point = planted + Vec3::Y * (height(ground, planted) + 0.0045);
        // Reserve the last six centimetres of the pelvis range for ledges.
        let slope = ((grade - 0.14).max(0.) * 0.52).min((0.14 - self.flex).max(0.));
        let depth = -height(ground, self.body);
        let (step, weight) = if let Some(rest) = self.rest
            && depth > 0.025
        {
            // Allow the pelvis to settle onto the low foot before locking.
            // At rest the body can descend by 5 mm per tick.
            let settled = smooth((f32::from(rest.elapsed) - 5.) / (4. + depth / 0.005));
            // Retain a little knee flexion on a lower tread as the hips
            // travel forward through the final weight transfer.
            (depth + 0.020, self.weight.min(settled))
        } else {
            ((depth - 0.025).max(0.) * self.approach, self.weight)
        };
        let mut compression = self.flex + slope.max(step);
        let mut weight = if track.crossing { 0. } else { weight };
        // A step can reach the upper tread late. Start the blend when
        // each shoe actually clears the lip, even if the body is already
        // over it. Preserve toe clearance until the swing foot comes down.
        if let Some(goal) = placement
            && self.supported
            // Wait inside the IK solver's 43 cm reach gate. Advancing
            // the fade outside it would acquire a full lock in one tick.
            && (sole - goal.point).length() < 0.40
            && let Some(surface) = goal.support(world, ground, track.transfer)
        {
            ground = surface;
            track.transfer = (track.transfer + 0.125).min(1.);
            let w = smooth(goal.weight.min(track.transfer));
            if w > 0. {
                ground.point = goal.point + Vec3::Y * 0.0045;
                weight = w;
                if goal.swing {
                    dy += 0.055 * 4. * w * (1. - w);
                }
                // Keep some knee flexion through the final weight transfer.
                compression = compression.max(0.025);
            }
        } else {
            track.transfer = 0.;
        }
        Some(FootTarget::Roll {
            pivot,
            rotation,
            translation: stride + Vec3::Y * dy,
            contact: self.supported.then_some(FootContact {
                support: ground,
                yaw: self.rest.map_or(0., |rest| rest.yaw),
                bounds: Some(SoleBounds {
                    heel,
                    toe: self.tip,
                    half_width: self.width,
                }),
                weight,
                compression,
            }),
        })
    }
}
