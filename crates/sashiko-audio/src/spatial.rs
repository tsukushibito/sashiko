//! Listener-relative positions, attenuation, obstruction and Doppler ratio.
pub(crate) mod hrtf;
mod reverb;
pub use reverb::ReverbZone;

use sashiko_math::{Pose3, Vec3};
#[derive(Default, Clone, Copy, Debug)]
pub struct AudioListener {
    pub pose: Pose3,
    pub velocity: Vec3,
}
#[derive(Clone, Copy, Debug, Default)]
pub enum Space {
    #[default]
    Flat,
    Plane,
    World,
}
#[derive(Clone, Copy, Debug)]
pub struct AudioEmitter {
    pub pose: Pose3,
    pub velocity: Vec3,
    pub space: Space,
    pub rolloff: f32,
    pub range: f32,
    pub directionality: f32,
    pub obstruction: f32,
    pub binaural: bool,
}
impl Default for AudioEmitter {
    fn default() -> Self {
        Self {
            pose: Pose3::IDENTITY,
            velocity: Vec3::ZERO,
            space: Space::Flat,
            rolloff: 0.25,
            range: 100.,
            directionality: 0.,
            obstruction: 0.,
            binaural: false,
        }
    }
}
fn finite(v: Vec3) -> bool {
    v.to_array().into_iter().all(|s| s.abs() <= 1e12)
}
impl AudioListener {
    pub(crate) fn valid(self) -> bool {
        finite(self.pose.translation) && finite(self.velocity)
    }
}
#[derive(Default, Clone, Copy)]
pub(crate) struct Spatial {
    pub volume: f32,
    pub pan: f32,
    pub ratio: f64,
    pub dir: Vec3,
}
impl AudioEmitter {
    pub(crate) fn valid(self) -> bool {
        finite(self.pose.translation)
            && finite(self.velocity)
            && self.range.is_finite()
            && self.range > 0.
            && (0.0..=10000.).contains(&self.rolloff)
            && (0.0..=1.).contains(&self.obstruction)
            && (0.0..=1.).contains(&self.directionality)
    }
    pub(crate) fn relative(self, l: AudioListener) -> Spatial {
        if matches!(self.space, Space::Flat) {
            return Spatial {
                volume: 1.,
                pan: 0.,
                ratio: 1.,
                dir: Vec3::ZERO,
            };
        }
        let mut delta = self.pose.translation - l.pose.translation;
        if matches!(self.space, Space::Plane) {
            delta = Vec3::new(delta.x(), delta.y(), 0.)
        }
        let d = delta.length();
        let normal = delta.normalize_or_zero();
        let dir = Vec3::new(
            normal.dot(l.pose.transform_vector(Vec3::X)),
            normal.dot(l.pose.transform_vector(Vec3::Y)),
            normal.dot(l.pose.transform_vector(Vec3::Z)),
        );
        let direct = 1.
            - self.directionality * (1. - normal.dot(self.pose.transform_vector(Vec3::Z)).max(0.));
        let volume = if d >= self.range {
            0.
        } else {
            direct * (1. - self.obstruction * 0.75) / (1. + self.rolloff * d)
        };
        let ratio = (343. + l.velocity.dot(normal).clamp(-171., 171.))
            / (343. + self.velocity.dot(normal).clamp(-171., 171.));
        Spatial {
            volume,
            pan: dir.x().clamp(-1., 1.) * d.min(1.),
            ratio: f64::from(ratio.clamp(0.5, 2.)),
            dir,
        }
    }
}
