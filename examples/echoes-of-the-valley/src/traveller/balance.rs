//! Character-specific anthropometry and foot loading. Evaluate the final
//! skeleton once and feed the result back on the next tick, without redoing IK.
use super::{MotionSet, RATE, Result, Travel, smooth, transitions::Kind};
use sashiko::{
    animation::{
        PoseWorkspace,
        character::{
            FootPlacement, FootTarget, LegChain,
            balance::{MassDistribution, RootOffset, Segment},
        },
        footing::Footbase,
    },
    math::{Pose3, Vec3},
    physics::ColliderId,
};

/// Approximate segment proportions following de Leva. Use the base of
/// the middle finger as a hand landmark on both rigs.
pub(super) fn distribution(set: &MotionSet) -> Result<MassDistribution> {
    let rig = set.rig();
    let neck = set.endpoint("neck")?;
    let head = rig.joint("HeadTop_End").unwrap_or(set.endpoint("body")?);
    let mut parts = Vec::with_capacity(15);
    let mut part = |a, b, fraction, mass| {
        parts.push(Segment {
            joints: [a, b],
            fraction,
            mass,
        })
    };
    part(head, neck, 0.5894, 0.0668);
    for side in ["l", "r"] {
        let arm = set.chain(&format!("arm_{side}"))?;
        let leg = set.chain(&format!("leg_{side}"))?;
        let ball = set.endpoint(&format!("toe_{side}"))?;
        let hand = set.endpoint(&format!("hand_{side}"))?;
        let (&[shoulder, elbow, wrist], &[hip, knee, ankle]) = (arm, leg) else {
            return Err("expected two-bone traveller limbs".into());
        };
        part(neck, hip, 0.4151, 0.4257 / 2.);
        part(shoulder, elbow, 0.5754, 0.0255);
        part(elbow, wrist, 0.4559, 0.0138);
        part(wrist, hand, 0.7474, 0.0056);
        part(hip, knee, 0.3612, 0.1478);
        part(knee, ankle, 0.4416, 0.0481);
        part(ankle, ball, 0.55, 0.0129);
    }
    Ok(MassDistribution::new(rig.skeleton(), &parts)?)
}

fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x(), 0., v.z())
}

/// The relaxed pose can put almost all the weight on one leg. Capture
/// that stance once, in model space, before any terrain corrections.
pub(super) struct RestPose {
    pub(super) feet: [Vec3; 2],
    pub(super) yaw: [f32; 2],
    bias: Vec3,
}

impl RestPose {
    pub(super) fn sample(
        pose: &PoseWorkspace,
        legs: &[LegChain; 2],
        mass: &MassDistribution,
    ) -> Result<Self> {
        let mut feet = [Vec3::ZERO; 2];
        let mut yaw = [0.; 2];
        for (i, leg) in legs.iter().enumerate() {
            let ankle = pose.joint(leg.tip).ok_or("missing idle ankle")?;
            feet[i] = Vec3::new(ankle[3][0], 0., ankle[3][2]);
            // Cooked rigs use unrotated model axes in bind.
            yaw[i] = ankle[2][0].atan2(ankle[2][2]);
        }
        let centre = flat(mass.centre(pose).ok_or("missing idle mass landmarks")?);
        let bias = centre - (feet[0] + feet[1]) * 0.5;
        Ok(Self { feet, yaw, bias })
    }
}

fn bound(v: Vec3, radius: f32) -> Vec3 {
    let d = v.dot(v);
    if d > radius * radius {
        v * (radius / d.sqrt())
    } else {
        v
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Floor {
    point: Vec3,
    normal: Vec3,
    weight: f32,
}

impl Floor {
    pub(super) fn observe(&mut self, target: FootTarget<ColliderId>) {
        if let FootTarget::Roll {
            contact: Some(c), ..
        } = target
        {
            self.point = c.support.point;
            self.normal = c.support.normal;
            self.weight = c.weight;
        }
    }

    fn uphill([left, right]: [Self; 2], left_share: f32, line: Vec3) -> Vec3 {
        // A foot over empty space has no valid world position. A missing
        // probe must never turn distance from the world origin into a step.
        let normal = right.normal + (left.normal - right.normal) * left_share;
        if left.normal.y() <= 0. || right.normal.y() <= 0. {
            return -flat(normal);
        }
        let step = (left.point - right.point).dot(normal);
        -flat(normal) + flat(line).normalize_or_zero() * step.clamp(-0.3, 0.3)
    }
}

#[derive(Clone, Copy)]
struct Shoe {
    position: Vec3,
    step: Vec3,
    weight: f32,
}

#[derive(Default)]
pub(super) struct Balance {
    root: RootOffset,
    velocity: Vec3,
    acceleration: Vec3,
    correction: Vec3,
    previous: Option<Vec3>,
    drift: Vec3,
    height: Option<(f32, f32)>,
    transition: u8,
    turning: bool,
    speed: f32,
    soles: [Option<Shoe>; 2],
    pub(super) rear: usize,
    pub(super) support: Option<usize>,
}

impl Balance {
    // Movement on platforms is measured relative to the platform. Never
    // integrate world-space position changes (teleports, carry or gravity).
    pub(super) fn advance(
        &mut self,
        travel: &Travel,
        residual: Vec3,
        height: f32,
        transfer: Option<(Kind, f32)>,
    ) -> Vec3 {
        if !travel.surface || travel.rolling {
            *self = Self::default();
            return Vec3::ZERO;
        }
        let velocity = if travel.speed == 0. {
            Vec3::ZERO
        } else {
            travel.planar
        };
        let impulse = self.velocity - velocity;
        self.velocity = velocity;
        self.acceleration += (-impulse * RATE.get() as f32 - self.acceleration) * 0.24;
        // The initial step leaves the loaded boot behind. On release the
        // same term lets the pelvis travel through the braking foot.
        let inertia = bound(impulse * 0.017 + residual * 0.18, 0.016);
        if let Some((kind, speed)) = transfer {
            self.transition = 8;
            self.turning = kind == Kind::Turn;
            self.speed = speed;
        } else {
            self.transition = self.transition.saturating_sub(1);
        }
        // Carry vertical velocity across the handoff. Constrain the change
        // from the in-place takes only, never a jump or movement over a riser.
        let (last, velocity) = self.height.unwrap_or((height, 0.));
        let dy = height - last;
        let filtered = (velocity * 0.45 + dy * 0.3).clamp(-0.022, 0.022);
        let y = ((filtered - dy) * smooth(f32::from(self.transition) / 8.)).clamp(-0.045, 0.045);
        self.height = Some((height + y, dy + y));
        self.root.advance(inertia, self.correction, 0.14, 1. / 6.) + Vec3::Y * y
    }

    /// A swing from the back of a sprint to the next plant can span more
    /// than a metre. Limit how quickly the ankle can close that distance
    /// before probing the ground at the adjusted position.
    pub(super) fn swing(&self, leg: usize, sole: Vec3, foot: &mut Footbase, turn: Option<Vec3>) {
        if self.transition == 0 {
            return;
        }
        let Some(previous) = self.soles[leg] else {
            return;
        };
        let last = previous.position;
        let velocity = previous.step;
        let wish = flat(sole + foot.stride) - last + self.velocity / RATE.get() as f32;
        let change = bound(wish - velocity, 0.040 + self.speed * 0.012);
        let step = bound(velocity + change, 0.070 + self.speed * 0.025);
        let amount = smooth(f32::from(self.transition) / 8.);
        foot.stride += bound(step - wish, if turn.is_some() { 0.46 } else { 0.32 }) * amount;
        // The new clip can be moving the shoe quickly on the last tick
        // before pinning. Brake against the actual post-IK sole, and only
        // while the same shoe is carrying weight in both samples.
        let last_sole = last - self.velocity / RATE.get() as f32;
        let load = smooth(foot.weight) * smooth(previous.weight);
        if let Some(left) = turn {
            let outward = if leg == 0 { left } else { -left };
            let lateral = (sole + foot.stride - self.root.metres()).dot(outward);
            // The hips are turning underneath a pinned shoe. Leave room
            // for the knee and the next landing before the feet cross.
            foot.stride += outward * (0.125 - lateral).max(0.);
            let planted = last_sole - self.root.metres();
            let space = planted.dot(outward);
            let stable = smooth((space + 0.01) / 0.075);
            foot.grip *= stable;
            let drift = last_sole - flat(sole + foot.stride);
            foot.stride += bound(drift, 0.08) * (stable * load * 0.8);
            // The knee can clear the other leg in just one sprint tick.
            // Give the ankle time to align even on this late landing.
            foot.weight = (foot.weight * stable).min(previous.weight + 0.4);
        } else if self.turning {
            // Follow the same contact into the loop until toe-off.
            // Straight stops have a separate landing plan on steps.
            let drift = last_sole - flat(sole + foot.stride);
            foot.stride += bound(drift, 0.10) * load;
        }
        // A turn and its outgoing stride may load the same shoe. Retain
        // the existing anchor across small dips during the crossfade,
        // easing out normally once the load transfers to the other foot.
        if (turn.is_some() || self.turning) && previous.weight == 1. {
            let retain = smooth((foot.weight - 0.8) / 0.1);
            foot.weight += retain * (1. - foot.weight);
        }
        let swing = smooth((step.length() - 0.035) / 0.10);
        foot.clearance += 0.016 * swing * (1. - foot.weight) * (1. - foot.lower) * amount;
    }

    pub(super) fn observe(
        &mut self,
        pose: &PoseWorkspace,
        frame: Pose3,
        feet: &FootPlacement<ColliderId>,
        floors: [Floor; 2],
        stopped: u8,
    ) {
        let mut boots = feet.feet();
        let pair = [boots.next().unwrap(), boots.next().unwrap()];
        let forward = frame.transform_vector(Vec3::Z);
        if stopped == 0 {
            // With a staggered idle, the last moving leg can be the
            // opposite of the leg that will settle on the lower tread.
            let [left, right] = super::assets().rest.feet;
            let stagger = left.z() - right.z();
            self.rear = if stagger.abs() > 0.05 {
                usize::from(stagger > 0.)
            } else {
                usize::from((pair[0].sole - pair[1].sole).dot(forward) > 0.)
            };
        }
        for (last, boot) in self.soles.iter_mut().zip(pair) {
            let relative = flat(boot.sole - frame.translation);
            let step = last.map_or(Vec3::ZERO, |shoe| {
                relative - shoe.position + self.velocity / RATE.get() as f32
            });
            *last = Some(Shoe {
                position: relative,
                step,
                weight: boot.weight,
            });
        }
        // Contact weight plus actual clearance distinguishes a toe still in
        // flight from a plant that is already carrying load on a slope.
        let loads = [0, 1].map(|i| {
            let floor = floors[i];
            let shoe = pair[i];
            if floor.normal.y() <= 0. {
                return 0.;
            }
            let gap = (shoe.sole - floor.point).dot(floor.normal);
            let near = smooth((0.055 - gap) / 0.045);
            if shoe.target.is_some() {
                1.
            } else {
                near * (0.32 + 0.60 * floor.weight)
            }
        });
        let sum = loads[0] + loads[1];
        self.support = if (loads[0] - loads[1]).abs() > 0.10 {
            Some(usize::from(loads[1] > loads[0]))
        } else {
            None
        };
        let assets = super::assets();
        let centre = assets.mass.centre(pose).expect("complete mass landmarks");
        let com = flat(frame.transform_vector(centre));
        let relative = self.previous.replace(com).map_or(Vec3::ZERO, |p| com - p);
        self.drift += (relative * RATE.get() as f32 - self.drift) * 0.2;
        if sum < 0.1 {
            self.correction = self.correction * 0.8;
            return;
        }
        let left_share = loads[0] / sum;
        let line = pair[0].sole - pair[1].sole;
        let mid = (pair[1].sole - frame.translation) + line * left_share + forward * 0.025;
        // The feet predict the next direction of load transfer. Ground slope
        // and the height difference across two separate treads contribute
        // to the same uphill term, even if the treads are individually flat.
        let uphill = Floor::uphill(floors, left_share, line);
        let error = flat(mid) - (com + self.drift * 0.045);
        let static_weight = smooth((f32::from(stopped) - 3.) / 10.);
        let double = smooth((loads[0].min(loads[1]) - 0.45) / 0.55);
        let effort = bound(self.acceleration * 0.0013, 0.037);
        let moving = bound(error * 0.10, 0.034) + uphill * 0.095 + effort;
        // A settled character must be able to maintain a split stance. Only
        // feed back the full error once both feet can oppose the root shift.
        let settled = static_weight * double;
        let target = if settled > 0. {
            // Preserve the authored weight shift only over matching
            // footprints. A riser can leave even two level boots centred
            // under the capsule instead of offset as they were in idle.
            let rest = &assets.rest;
            let offset = frame.transform_vector((rest.feet[0] + rest.feet[1]) * 0.5);
            let displaced = flat(mid - forward * 0.025) - offset;
            let level = 1. - smooth(uphill.length().max(displaced.length()) / 0.10);
            let bias = frame.transform_vector(rest.bias) - forward * 0.025;
            let balanced = self.root.metres() + bound(error + bias * level, 0.06);
            moving + (balanced - moving) * settled
        } else {
            moving
        };
        self.correction = bound(target, 0.11);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_tread_never_pulls_the_body_towards_the_free_foot() {
        let ground = Floor {
            point: Vec3::new(0., 23., 0.),
            normal: Vec3::Y,
            weight: 1.,
        };
        assert_eq!(
            Floor::uphill([ground, Floor::default()], 1., Vec3::X),
            Vec3::ZERO
        );
        let step = Floor {
            point: ground.point + Vec3::Y * 0.2,
            ..ground
        };
        assert!((Floor::uphill([ground, step], 0.5, Vec3::X).x() + 0.2).abs() < 1e-5);
    }

    #[test]
    fn displayed_root_lags_an_acceleration_and_clears_on_flight_or_dodge() {
        let mut balance = Balance::default();
        let mut travel = Travel {
            grounded: true,
            surface: true,
            in_flight: false,
            rolling: false,
            planar: Vec3::Z,
            speed: 1.,
            vertical: 0.,
        };
        for roll in [false, true] {
            let start = balance.advance(&travel, Vec3::ZERO, 0.9, Some((Kind::Start, 1.)));
            assert!(start.z() < 0.);
            for _ in 0..50 {
                let shift = balance.advance(&travel, -Vec3::Z, 0.9, Some((Kind::Start, 1.)));
                assert!(shift.length() <= 0.14001);
            }
            travel.surface = roll;
            travel.rolling = roll;
            assert_eq!(balance.advance(&travel, Vec3::Z, 0.9, None), Vec3::ZERO);
            assert_eq!(balance.root.metres(), Vec3::ZERO);
            travel.surface = true;
            travel.rolling = false;
        }
    }
}
