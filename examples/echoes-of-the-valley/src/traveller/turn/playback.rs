//! Timing, displacement and contact windows for a selected one-shot.
use super::{Kind, Result, Selection, dir, smooth, turn_ticks};
use sashiko::{animation::footing::Footbase, math::Vec3, space::ThirdPerson};

pub(super) const CUT_IN: u8 = 5;

#[derive(Clone, Copy)]
pub(super) struct Play {
    pub(super) selection: Selection,
    pub(super) heading: f32,
    pub(super) angle: f32,
    pub(super) tick: u8,
    pub(super) length: u8,
    entry: f64,
    yaw: f64,
    played_yaw: f64,
    landing: Vec3,
}

impl Play {
    pub(super) fn new(
        selection: Selection,
        heading: f32,
        angle: f32,
        motion: &ThirdPerson,
    ) -> Result<Self> {
        let timeline = selection.clip.timeline();
        let entry = selection.frame as f64 / timeline.frames() as f64;
        let yaw = timeline.phase_motion(entry, 1.)?.yaw;
        let length = match selection.take.kind {
            Kind::Turn => turn_ticks(angle),
            Kind::Start => ((timeline.frames() - selection.frame) * 3 / 4) as u8,
            Kind::Stop => ((timeline.frames() - selection.frame) as u8).min(23),
        };
        // Put the incoming foot under the predicted body at mid-stance.
        // Accumulate only resolved travel after this decision. A platform
        // carrying both feet must carry the forecast with it.
        let landing = if selection.take.kind != Kind::Start {
            let leg = 1 - selection.take.leg;
            let window = selection.take.contacts[leg];
            let mid = (window.start + window.duration * 0.5 - entry) / (1. - entry);
            let ticks = if selection.take.kind == Kind::Stop {
                u16::from(length)
            } else {
                (mid * f64::from(length)).round().max(1.) as u16
            };
            let [path] = motion.predict([ticks - 1]);
            let forward = dir(heading + angle);
            let offset = if selection.take.kind == Kind::Stop {
                // Match the incoming plant to the idle that will take over.
                // An asymmetric stance can put both ankles on the same side.
                super::assets().rest.feet[leg]
            } else {
                Vec3::X * if leg == 0 { 0.11 } else { -0.11 }
            };
            path + Vec3::Y.cross(forward) * offset.x() + forward * offset.z()
        } else {
            Vec3::ZERO
        };
        Ok(Self {
            selection,
            heading,
            angle,
            tick: 0,
            length,
            entry,
            yaw,
            played_yaw: 0.,
            landing,
        })
    }

    pub(super) fn phase(&self) -> f64 {
        1. - (1. - self.entry) * f64::from(self.length - self.tick) / f64::from(self.length)
    }

    pub(super) fn weight(&self) -> f32 {
        let t = f32::from(self.tick);
        let remaining = f32::from(self.length - self.tick);
        smooth(t / f32::from(CUT_IN))
            * smooth(remaining / 9.)
            * match self.selection.take.kind {
                Kind::Turn => 1.,
                Kind::Start => 0.84,
                Kind::Stop => 0.91,
            }
    }

    /// Integrate once. The recorded displacement is in the local frame
    /// at the start of this tick, before the visual turn.
    pub(super) fn advance(&mut self, heading: f32, travel: Vec3) -> Result<Vec3> {
        if self.tick > 0 {
            self.landing = self.landing - travel;
        }
        let from = self.phase();
        self.tick += 1;
        let delta = self
            .selection
            .clip
            .timeline()
            .phase_motion(from, self.phase())?;
        self.played_yaw += delta.yaw;
        let [left, _, forward] = delta.translation;
        let facing = dir(heading);
        let step = facing * forward as f32 + Vec3::Y.cross(facing) * left as f32;
        Ok((step - travel) * self.weight())
    }

    pub(super) fn desired_heading(&self) -> f32 {
        let linear = f32::from(self.tick) / f32::from(self.length);
        let measured = if self.yaw.abs() > 0.1 {
            (self.played_yaw / self.yaw) as f32
        } else {
            linear
        };
        // Keep the recorded transfer between legs but bound irregular pelvis
        // samples. The last tick always arrives at the requested heading.
        let u = linear + (measured - linear).clamp(-0.16, 0.16) * 0.58;
        self.heading + self.angle * u
    }
    /// Synchronize the outgoing loop once, while it contributes least. At
    /// launch the idle pose hides the seek. During a cut, time the next
    /// heel strike from the incoming foot's window in the selected take.
    pub(super) fn alignment(&self) -> Option<(f64, usize)> {
        let p = self;
        let take = p.selection.take;
        match (take.kind, p.tick) {
            (Kind::Start, 1) | (Kind::Turn, CUT_IN) => {
                let landing = 1 - take.leg;
                let phase = 0.5 * landing as f64;
                let time = (take.contacts[landing].start - p.entry) / (1. - p.entry);
                let ticks = time * f64::from(p.length) - f64::from(p.tick - 1);
                // On a cut the incoming foot is already carrying the body
                // when the loop takes over. Leave the heel roll for starts.
                let stance = match take.kind {
                    Kind::Turn if take.running() => 0.23,
                    Kind::Turn => 0.13,
                    _ => 0.04,
                };
                let phase = (phase + stance - ticks * take.phase_step).rem_euclid(1.);
                Some((phase, landing))
            }
            _ => None,
        }
    }

    /// Use each one-shot's actual foot windows. Blend the edges in time and
    /// let the stance pin release before dragging a leg beyond its reach.
    pub(super) fn foot(&self, leg: usize, foot: &mut Footbase, sole: Vec3) {
        let p = self;
        let take = p.selection.take;
        let contact = take.contacts[leg];
        let t = p.phase();
        let scale = f64::from(p.length) / (1. - p.entry);
        let from = ((t - contact.start) * scale) as f32;
        let to = ((contact.start + contact.duration - t) * scale) as f32;
        // A late touchdown may overlap the crossfade back to the loop.
        // Keep its first full plant so the landing and its marker survive.
        let fade = if take.kind == Kind::Turn && leg != take.leg {
            (((1. - contact.start) * scale).floor() as f32).clamp(3., 6.)
        } else {
            6.
        };
        let w = smooth(f32::from(p.tick) / 3.) * smooth(f32::from(p.length - p.tick) / fade);
        let landed = smooth(1. + from / 3.);
        let hold = landed * smooth(1. + to / 4.);
        // At running speed the heel and toe can touch either side of full
        // support. Follow the floor for one more tick at each edge without
        // extending the pin or changing the walking heel strike.
        let contact = if take.kind == Kind::Turn && take.running() {
            smooth((from + 4.) / 3.) * smooth((to + 5.) / 4.)
        } else {
            hold
        };
        let blend = |x: f32, y: f32| x + (y - x) * w;
        foot.weight = blend(foot.weight, hold);
        if take.kind == Kind::Stop && leg == take.leg {
            // The final idle posture is a new stance. Release the braking
            // plant before it can leave the legs spread at sprint distance.
            let until_idle = f32::from(p.length - p.tick);
            let release = smooth((until_idle - 4.) / 5.);
            let settle = smooth((4. - until_idle) / 3.);
            foot.weight = foot.weight * release + settle;
        }
        foot.grip = blend(foot.grip, hold * 0.92);
        foot.lower = blend(foot.lower, contact);
        foot.align = blend(foot.align, contact);
        foot.stride = foot.stride * (1. - w);
        foot.flex = foot.flex.max(0.040 * w);
        let swing = smooth(f32::from(p.tick) / 8.) * smooth(f32::from(p.length - p.tick) / 7.);
        foot.clearance = blend(foot.clearance, 0.032 * (1. - contact) * swing);
        if take.kind != Kind::Start && leg != take.leg {
            let error = p.landing - sole;
            let d = Vec3::new(error.x(), 0., error.z());
            let reach = if take.kind == Kind::Stop {
                // This is already the final stance. Avoid having to slide
                // the incoming foot back again during the blend to idle.
                smooth((from + 8.) / 8.) * smooth(f32::from(p.tick) / 7.)
            } else {
                smooth((from + 6.) / 6.) * smooth((to + 5.) / 5.) * w
            };
            // The longer walking stance needs more room to place the shoe
            // ahead of the turning body before it is pinned.
            let radius = if take.kind == Kind::Turn && !take.running() {
                0.38
            } else {
                0.28
            };
            foot.stride += d * (reach * radius / d.length().max(radius));
            foot.grip *= 1. - reach;
        }
        if take.kind == Kind::Turn {
            let lift = smooth((1. - to) / 4.) * smooth((to + 9.) / 5.);
            foot.clearance += 0.052 * lift * w;
            if take.running() {
                // Keep the toe on the surface through the loaded part of
                // the cut. Reserve extra swing clearance for flight.
                let support = smooth((from + 6.) / 3.) * smooth((to + 8.) / 4.);
                foot.clearance *= 1. - support * w;
            }
            if leg != take.leg && take.running() {
                // The incoming leg rolls through the forefoot once the
                // flat window ends. Let it push off into the running loop.
                let roll =
                    landed * smooth((to + 8.) / 4.) * smooth(f32::from(p.length - p.tick) / 4.);
                foot.clearance *= 1. - landed;
                foot.lower = foot.lower.max(roll);
                foot.grip = foot.grip.max(roll * 0.95);
            }
        }
        if take.kind == Kind::Stop {
            let left = f32::from(p.length - p.tick);
            // Lift the braking foot for the short gathering step, once the
            // rear foot has arrived. Let the toe roll on the supporting leg.
            let lift = if leg == take.leg {
                smooth((10. - left) / 4.) * smooth((left - 1.) / 4.)
            } else {
                smooth(f32::from(p.tick) / 3.) * smooth(-from / 4.)
            };
            foot.clearance = foot.clearance.max(0.045 * lift);
            foot.lower *= 1. - lift;
            foot.align *= 1. - lift;
        }
        if w > 0.5 {
            foot.bearing = hold >= 0.5;
        }
    }
}
