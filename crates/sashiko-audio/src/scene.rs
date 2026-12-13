use super::*;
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
/// Map fixed ticks to the audio clock without cumulative fractional drift.
#[derive(Clone, Copy, Debug)]
pub struct TickClock {
    start: u64,
    hz: std::num::NonZeroU32,
    last: Option<u64>,
}
impl TickClock {
    pub fn new(start: u64, hz: std::num::NonZeroU32) -> Self {
        Self {
            start,
            hz,
            last: None,
        }
    }
    pub fn frame(&self, tick: u64) -> u64 {
        self.start.saturating_add(
            (tick as u128 * RATE as u128 / self.hz.get() as u128).min(u64::MAX as u128) as u64,
        )
    }
    /// Invoke once per committed update, never once per presentation retry.
    pub fn commit(&mut self, tick: u64) -> Option<u64> {
        if self.last.is_some_and(|n| tick <= n) {
            return None;
        }
        self.last = Some(tick);
        Some(self.frame(tick))
    }
}
#[derive(Clone, Debug)]
pub struct Take {
    pub clip: ClipId,
    pub locale: String,
    pub subtitle: u32,
}
pub struct SoundCue {
    takes: Vec<Take>,
    state: u64,
    last: Option<usize>,
    pub gain_variation: f32,
    pub pitch_variation: f32,
}
impl SoundCue {
    pub fn new(takes: Vec<Take>, seed: u64) -> Result<Self> {
        if takes.is_empty() {
            return Err(AudioError::Invalid);
        }
        Ok(Self {
            takes,
            state: seed,
            last: None,
            gain_variation: 0.,
            pitch_variation: 0.,
        })
    }
    fn random(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.state >> 32) as u32
    }
    /// Empty locale is the fallback. Choose without immediate repetition where possible.
    pub fn trigger(
        &mut self,
        c: &mut AudioController,
        locale: &str,
        mut p: Play,
    ) -> Result<VoiceId> {
        let locale = if self.takes.iter().any(|v| v.locale == locale) {
            locale
        } else {
            ""
        };
        let choices = self.takes.iter().filter(|v| v.locale == locale).count();
        if choices == 0 {
            return Err(AudioError::Invalid);
        }
        let mut choice = self.random() as usize % choices;
        let mut i = self
            .takes
            .iter()
            .enumerate()
            .filter(|(_, v)| v.locale == locale)
            .nth(choice)
            .unwrap()
            .0;
        if Some(i) == self.last && choices > 1 {
            choice = (choice + 1) % choices;
            i = self
                .takes
                .iter()
                .enumerate()
                .filter(|(_, v)| v.locale == locale)
                .nth(choice)
                .unwrap()
                .0;
        }
        let rand = |x: u32| x as f32 / u32::MAX as f32 * 2. - 1.;
        p.gain *= 1. + rand(self.random()) * self.gain_variation;
        p.semitones += rand(self.random()) * self.pitch_variation;
        p.subtitle = self.takes[i].subtitle;
        let v = c.play(self.takes[i].clip, p)?;
        self.last = Some(i);
        Ok(v)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct StartNotice {
    pub id: VoiceId,
    pub owner: u64,
    pub frame: u64,
    pub subtitle: u32,
    pub kind: u32,
    pub position: Vec3,
}
