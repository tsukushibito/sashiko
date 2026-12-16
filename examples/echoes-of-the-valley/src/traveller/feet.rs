//! Translate the valley gait and authored contact windows to per-shoe weights.
use super::{EASY_RUN, MotionSettings, Result, WALK, smooth};
use sashiko::{
    animation::{
        ContactWindow, MotionSet, PoseWorkspace,
        footing::{FootShape, Footbase, Rest},
    },
    math::{Pose3, Vec3},
};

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

/// Probe dimensions in metres from the rig's ball joint to the shoe edges.
#[derive(Clone, Copy)]
pub(super) struct Shoe {
    pub(super) tip: f32,
    half_width: f32,
    // Signed adjustment from the probe plane to the skinned sole,
    // first while rolling freely, then while levelling the foot.
    clearance: [f32; 2],
}

impl Shoe {
    pub(super) const MANNEQUIN: Self = Self {
        tip: 0.092,
        half_width: 0.066,
        // The rounded heel and tip sit above the bind plane. Account for
        // their contact surface while rolling through the flat proxy.
        clearance: [-0.006, -0.006],
    };
    #[cfg(any(test, all(windows, feature = "desktop")))]
    pub(super) const ARCHER: Self = Self {
        tip: 0.112,
        half_width: 0.065,
        // The toe of the boot extends below its bind plane. Allow for
        // that extra depth as the ankle straightens during a cut.
        clearance: [0.003, 0.009],
    };
}

/// A shorter side step releases its trailing foot sooner. Resolve the
/// authored intervals once per endpoint and blend during diagonal travel.
pub(super) struct Stance {
    pub(super) shoe: FootShape,
    clearance: [f32; 2],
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
    pub(super) fn load(set: &MotionSet, tip: usize, toe: &str, size: Shoe) -> Result<Self> {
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
            shoe: FootShape::new(set.rig().bind_pose(), toe, size.tip, size.half_width)?,
            clearance: size.clearance,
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

    pub(super) fn sole_clearance(&self, weight: f32) -> f32 {
        let [free, flat] = self.clearance;
        free + (flat - free) * weight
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
        let mut foot = self.shoe.sample(pose, frame)?;
        // Jump and evade retain their authored poses, with a collision floor
        // even on the first frame back on land.
        if !gait.supported {
            return Some(foot);
        }
        foot.supported = true;
        if gait.speed == 0. {
            // Let the trailing foot catch up after braking.
            foot.weight = smooth((f32::from(gait.stopped) - 5.) / 4.);
            // Match the capsule's small gap to the ground. The IK solver
            // adds any extra bend needed to reach a different tread.
            foot.flex = 0.005 * foot.weight;
            foot.align = foot.weight;
            foot.lower = foot.weight;
            foot.approach = 1.;
            foot.rest = Some(Rest {
                elapsed: gait.stopped,
                trailing: false,
                yaw: 0.,
            });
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
            0.15 - 0.09 * gait.sprint + 0.08 * walk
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
            running * smooth((time - start + 0.045) / 0.035) * smooth((end + 0.194 - time) / 0.072);
        foot.balance = smooth((time - transfer) / land);
        foot.lower = smooth(time.min(release - time) / 0.08) * walk + stance * (1. - walk);
        // Through push-off the heel is free, but the ball can still
        // support the leg. Keep a small reserve of reach at running speed.
        let push = running * smooth((time + 0.10) / 0.10) * smooth((0.34 - time) / 0.05);
        foot.lower = foot.lower.max(push);
        foot.flex = foot.flex.max(0.015 * running);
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
