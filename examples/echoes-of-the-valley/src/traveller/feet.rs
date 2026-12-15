//! Place both boots on the current terrain, independently of gait locks.
use super::{EASY_RUN, MotionSettings, Result, WALK, stop::Placement};
use sashiko::{
    animation::{ContactWindow, FootContact, FootSupport, FootTarget, MotionSet, PoseWorkspace},
    math::{Pose3, Rotation3, Vec3},
    physics::{Bodies, ColliderId, PhysicsWorld},
};

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) struct Stride {
    pub phase: f64,
    pub velocity: [f32; 2],
    pub speed: f32,
    pub sprint: f32,
    pub stopped: u8,
    pub walking: bool,
    pub supported: bool,
    pub drop: f32,
}

impl Stride {
    // Side and rear takes travel less per cycle than forward locomotion.
    // Use the heading resolved by the character controller.
    pub(super) fn scale(travel: Vec3, facing: Vec3) -> f32 {
        let direction = travel.normalize_or_zero();
        let lateral = direction.dot(Vec3::Y.cross(facing)).abs();
        let rear = (-direction.dot(facing)).max(0.);
        1. - 0.30 * smooth(lateral) - 0.20 * smooth(rear)
    }

    // Side and rear travel keep widening past the first running clip
    // (EASY_RUN), up to the normal full-stick speed in metres per second.
    fn run_strength(&self) -> f32 {
        ((self.speed - WALK) / (MotionSettings::default().walk - WALK)).clamp(0., 1.)
    }

    fn stride_offset(&self, time: f32) -> Vec3 {
        let [x, z] = self.velocity;
        let lateral = (x.abs() / self.speed).min(1.);
        let rear = (-z / self.speed).max(0.);
        let run = self.run_strength();
        // Distribute residual travel around mid-stance. Return the offset
        // while the leg is in the air so that a release cannot kick it back.
        let support = smooth((time + 0.23) / 0.23) * smooth((0.65 - time) / 0.25);
        let travel = (0.21 - time).clamp(-0.20, 0.20) * support;
        let length = (lateral + rear).min(1.) * (0.25 + 0.57 * run);
        Vec3::new(x, 0., z) * (length * travel / self.speed.max(WALK))
    }
}

// Give the hips time to settle before the leading leg has to reach a
// lower tread. Project back to the body to exclude a continuous slope.
pub(super) fn drop_ahead(world: &PhysicsWorld, body: Vec3, travel: Vec3, speed: f32) -> f32 {
    if speed <= 0. {
        return 0.;
    }
    let lead = body + travel * (0.43_f32.min(0.58 / speed));
    let Some(hit) = FootSupport::cast(world, lead, 0.30, 0.40) else {
        return 0.;
    };
    let depth = -height(hit, body) - 0.025;
    if (0.025..0.36).contains(&depth) {
        depth
    } else {
        0.
    }
}

/// A shorter side step releases its trailing foot sooner. Resolve the
/// authored intervals once per endpoint and blend during diagonal travel.
pub(super) struct Stance {
    pub(super) toe: usize,
    pub(super) toe_height: f32,
    pub(super) heel: ContactWindow,
    pub(super) forefoot: ContactWindow,
    walk: ContactWindow,
    back: ContactWindow,
    side: [ContactWindow; 2],
    run: ContactWindow,
    retreat: ContactWindow,
    strafe: [ContactWindow; 2],
    sprint: ContactWindow,
}

impl Stance {
    pub(super) fn load(set: &MotionSet, tip: usize, toe: &str) -> Result<Self> {
        let toe = set.endpoint(toe)?;
        let contact = |name| -> Result<ContactWindow> {
            set.clip(name)?
                .timeline()
                .contact(tip)
                .ok_or_else(|| format!("missing foot contact for {name}").into())
        };
        let heel = contact("stroll")?;
        let forefoot = set
            .clip("stroll")?
            .timeline()
            .contact(toe)
            .ok_or("missing walking footbase, regenerate the traveller")?;
        let land = (forefoot.start - heel.start).rem_euclid(1.);
        let flat = heel.duration - land;
        if !(land > 0. && flat > 0. && flat < forefoot.duration && land + forefoot.duration < 1.) {
            return Err("invalid heel and toe contact order".into());
        }
        Ok(Self {
            toe,
            toe_height: set.rig().bind_matrix(toe).ok_or("missing toe joint")?[3][1],
            heel,
            forefoot,
            walk: ContactWindow {
                start: forefoot.start,
                duration: flat,
            },
            back: contact("back")?,
            side: [contact("left")?, contact("right")?],
            run: contact("run")?,
            retreat: contact("retreat")?,
            strafe: [contact("strafe_l")?, contact("strafe_r")?],
            sprint: contact("sprint")?,
        })
    }

    fn blended(&self, [x, z]: [f32; 2], speed: f32, sprint: f32) -> ContactWindow {
        let run = ((speed - WALK) / (EASY_RUN - WALK)).clamp(0., 1.);
        let side = usize::from(x < 0.);
        let lateral = (x.abs() / speed.max(0.1)).min(1.);
        let forward = if z < 0. {
            self.back.lerp(self.retreat, run)
        } else {
            self.walk.lerp(self.run, run).lerp(self.sprint, sprint)
        };
        forward.lerp(self.side[side].lerp(self.strafe[side], run), lateral)
    }

    pub(super) fn footbase(
        &self,
        pose: &PoseWorkspace,
        frame: Pose3,
        gait: &Stride,
    ) -> Option<Footbase> {
        let toe = pose.joint(self.toe)?;
        let column = |i: usize| {
            let [x, y, z, _] = toe[i];
            Vec3::new(x, y, z)
        };
        let ball = frame.transform_point(column(3) - column(1) * self.toe_height);
        let mut foot = Footbase {
            ball,
            body: frame.translation,
            tip: ball + frame.transform_vector(column(2)) * 0.112,
            width: frame.transform_vector(column(0)) * 0.065,
            ..Footbase::default()
        };
        // Jump and evade retain their authored poses, with a collision floor
        // even on the first frame back on land.
        if !gait.supported {
            return Some(foot);
        }
        foot.supported = true;
        if gait.speed == 0. {
            // Let the trailing foot catch up after braking.
            foot.weight = smooth((f32::from(gait.stopped) - 5.) / 4.);
            foot.flex = 0.015 * foot.weight;
            foot.align = foot.weight;
            foot.lower = foot.weight;
            foot.approach = 1.;
            foot.rest = Some(gait.stopped);
            return Some(foot);
        }

        let speed = gait.speed;
        let forward = gait.velocity[1] / speed;
        let walk = if gait.walking {
            (speed / (0.5 * WALK)).min(1.)
                * ((EASY_RUN - speed) / (EASY_RUN - WALK)).clamp(0., 1.)
                * ((forward - 0.7) / 0.3).clamp(0., 1.)
        } else {
            0.
        };
        let side = (gait.velocity[0].abs() / speed).min(1.);
        let back = (-forward).max(0.);
        let run = gait.run_strength();
        foot.flex =
            (smooth(side + back) * (0.015 + 0.032 * run) * (speed / WALK).min(1.)).max(gait.drop);
        let contact = self.blended(gait.velocity, speed, gait.sprint);
        let t = (gait.phase - self.heel.start).rem_euclid(1.) as f32;
        let start = (contact.start - self.heel.start).rem_euclid(1.) as f32;
        let start = if start > 0.5 { start - 1. } else { start };
        let limit = if forward < 0.8 {
            0.13 - 0.04 * gait.sprint
        } else {
            0.15 - 0.09 * gait.sprint
        };
        let end = start + (contact.duration as f32).min(limit);
        // Shorter stances at speed leave the ankle free for the toe push.
        let time = if t > 0.72 { t - 1. } else { t };
        foot.bearing = (0.10..0.49).contains(&t);
        foot.travel =
            frame.transform_vector(Vec3::new(gait.velocity[0], 0., gait.velocity[1])) / speed;
        foot.stride = frame.transform_vector(gait.stride_offset(time));
        let ramp = 0.045 + 0.025 * gait.sprint;
        // Wait for the heel roll on the short walking overlap. The
        // alignment reaches full weight just inside the flat interval.
        let fade_in = ramp * (1. - 0.35 * walk);
        foot.weight =
            smooth(1. + (time - start - 0.008 * walk) / fade_in) * smooth(1. + (end - time) / ramp);
        let land = (self.forefoot.start - self.heel.start).rem_euclid(1.) as f32;
        let release = land + self.forefoot.duration as f32;
        let transfer = self.walk.duration as f32 * 0.5;
        let swing = ((t - release) / (1. - release) - 0.20).clamp(0., 0.68) / 0.68;
        let on_plane = smooth((time + 0.12) / (land + 0.12)) * smooth((land + 0.20 - time) / 0.20);
        let stance = smooth((time + 0.10) / 0.14) * smooth((end + 0.17 - time) / 0.17);
        foot.align = on_plane * walk + stance * (1. - walk);
        // During a run the heel can already be down before the short
        // flat window. Brake travel in the terrain plane independently
        // of ankle rotation, then free it as the toe leaves the floor.
        let running = smooth((speed - WALK) / (EASY_RUN - WALK)) * smooth(forward);
        foot.grip =
            running * smooth((time - start + 0.045) / 0.035) * smooth((end + 0.134 - time) / 0.072);
        foot.balance = smooth((time - transfer) / land);
        foot.lower = smooth(time.min(release - time) / 0.08) * walk + stance * (1. - walk);
        // At a near standstill the capsule can slide back down a riser
        // while the stride clock barely advances. Let either shoe reach
        // the lower support instead of waiting for its next heel strike.
        let settle = smooth((0.40 - speed) / 0.22);
        foot.approach =
            settle.max(smooth((time + 0.20) / 0.22) * smooth((release + 0.05 - time) / 0.10));
        foot.clearance = 0.03 * (4. * swing * (1. - swing)).powi(2) * walk;
        let passing = smooth((t - 0.43) / 0.27) * smooth((1. - t) / 0.23);
        foot.clearance += (0.028 + 0.038 * run) * passing * (side + back).min(1.);
        Some(foot)
    }
}

#[derive(Default)]
pub(super) struct Footbase {
    ball: Vec3,
    body: Vec3,
    flex: f32,
    tip: Vec3,
    width: Vec3,
    stride: Vec3,
    travel: Vec3,
    supported: bool,
    bearing: bool,
    rest: Option<u8>,
    weight: f32,
    grip: f32,
    balance: f32,
    align: f32,
    lower: f32,
    approach: f32,
    clearance: f32,
}

type Surface = FootSupport<ColliderId>;

fn height(surface: Surface, point: Vec3) -> f32 {
    (surface.point - point).dot(surface.normal) / surface.normal.y()
}

// The probes use the actual animated shoe. Project across triangle seams,
// but never join the top and bottom of a step into an imaginary ramp.
#[derive(Default, Clone, Copy)]
pub(super) struct Track {
    previous: Option<Vec3>,
    advance: Vec3,
    crossing: bool,
    transfer: f32,
    floor: Option<f32>,
}

fn cast(world: &PhysicsWorld, point: Vec3) -> Option<Surface> {
    // Keep the lower tread in range even at the apex of a swing above
    // a high step. Losing it here would discard the ongoing correction.
    FootSupport::cast(world, point, 0.40, 0.80)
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
        direction: Vec3,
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
        if high.point == low.point && direction != Vec3::ZERO {
            for sample in [sole + direction * 0.53, sole - direction * 0.25] {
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

impl Track {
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
        let ascending = if standing {
            // Use the settled capsule to choose the tread. The idle clip
            // can still swing the toe back and forth across the lip.
            foot.body.y() >= low.point.y() + rise * 0.5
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
            desired = (0.025 - along).clamp(0., 0.21);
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
        let terrain = Terrain::sample(world, sole, probes, foot.travel)?;
        let velocity = self.previous.map_or(Vec3::ZERO, |last| sole - last);
        self.previous = Some(sole);
        self.crossing = false;
        let (mut ground, offset) = self.tread(world, terrain, sole, probes, velocity, foot);
        // When braking or reversing on the lip, the previous horizontal
        // correction may still put the toe over the upper tread even when
        // the authored footprint has cleared it.
        if offset != Vec3::ZERO
            && self
                .floor
                .is_some_and(|floor| floor > sole.y() + height(ground, sole) + 0.025)
        {
            for p in probes {
                if let Some(hit) = cast(world, p + offset)
                    && !continuous(ground, hit)
                    && height(ground, hit.point) < -0.025
                {
                    ground = hit;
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

impl Placement {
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
    pub(super) fn target(
        &self,
        sole: Vec3,
        world: &PhysicsWorld,
        track: &mut Track,
        placement: Option<Placement>,
    ) -> Option<FootTarget<ColliderId>> {
        if !self.supported {
            // A jump or dodge may change direction away from the last step.
            // Only the footprint itself can raise the shoe during flight.
            *track = Track::default();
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
            *track = Track::default();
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
        let (step, weight) = if let Some(ticks) = self.rest
            && depth > 0.025
        {
            // Allow the pelvis to settle onto the low foot before locking.
            // At rest the body can descend by 5 mm per tick.
            let settled = smooth((f32::from(ticks) - 5.) / (4. + depth / 0.005));
            (depth, self.weight.min(settled))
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
                weight,
                compression,
            }),
        })
    }
}
