//! Short, non-musical sounds generated once when the valley opens. Share the
//! landscape's device and mix the moving rain separately from the downpour.
use super::*;
use crate::{
    combat::{Hit, Kind},
    game::{BOW_COOLDOWN, EVADE, SWING},
    trail::flat,
};
use sashiko::audio::{AudioClip, AudioController, BusId, ClipId, Play, RATE, VoiceId};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq)]
enum Cue {
    Step,
    Timber,
    Bow,
    Swing,
    Strike,
    Parry,
    Cleanse,
    Hoof,
    Shower,
}

use Cue::*;
const CUES: [Cue; 9] = [
    Step, Timber, Bow, Swing, Strike, Parry, Cleanse, Hoof, Shower,
];

fn clip(cue: Cue) -> Result<AudioClip> {
    let duration = match cue {
        Shower => 2.,
        Cleanse => 0.91,
        Bow | Parry => 0.49,
        _ => 0.24,
    };
    let len = (RATE as f32 * duration) as usize;
    let mut frames = vec![[0.; 2]; len];
    let mut seed = 3271_u32 + cue as u32;
    let (mut bass, mut mid) = (0., 0.);
    for (i, pair) in frames.iter_mut().enumerate() {
        let t = i as f32 / RATE as f32;
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed >> 8) as f32 / 8388608. - 1.;
        bass += 0.033 * (noise - bass);
        mid += 0.42 * (noise - mid);
        let air = mid - bass;
        let impulse = |hz: f32, damping: f32| (TAU * t * hz).sin() * (-damping * t).exp();
        let signal = match cue {
            Step => (2.3 * bass + 0.17 * air) * (-23. * t).exp(),
            Timber => {
                0.33 * impulse(176., 33.) + 0.13 * impulse(430., 41.) + air * (-52. * t).exp()
            }
            Bow => {
                0.23 * impulse(211. - 85. * t, 16.)
                    + 0.18 * impulse(613. - 320. * t, 29.)
                    + 0.62 * air * (-19. * t).exp()
            }
            Swing => (bass * 1.72 + 0.58 * air) * (PI * t / duration).sin().powi(3),
            Strike => (bass * 2.1 + air) * (-31. * t).exp() + 0.42 * impulse(103., 19.),
            Parry => {
                0.30 * impulse(1577., 20.) + 0.15 * impulse(2681., 11.) + air * (-46. * t).exp()
            }
            Cleanse => {
                let spray = air * 0.36 * (-3.5 * t).exp();
                let bubble = impulse(913. + 1940. * t, 14.) + impulse(1511. + 738. * t, 7.);
                spray + bubble * 0.086
            }
            Hoof => 0.37 * impulse(133., 24.) + 0.23 * impulse(503., 48.) + air * (-59. * t).exp(),
            Shower => air * 0.32 + bass * 0.4,
        };
        let fade = (i.min(len - i - 1) as f32 / 48.).min(1.);
        *pair = [signal.clamp(-1., 1.) * fade; 2];
    }
    let sound = AudioClip::pcm(frames, RATE)?;
    Ok(if cue == Shower {
        sound.with_loop(0, len as u64)?
    } else {
        sound
    })
}

pub(super) struct Foley {
    clips: [ClipId; CUES.len()],
    rain: VoiceId,
    last: [f32; 2],
    step: u32,
    hoof: u32,
}

fn direction(game: &Game, point: Vec3) -> [f32; 2] {
    let delta = point - game.hunter.feet;
    let distance = delta.length();
    let gain = (1. - distance / 36.).clamp(0., 1.);
    let pan = flat(delta).normalize_or_zero().dot(game.view.axes()[0]) * 0.86;
    [gain, pan]
}

impl Foley {
    pub fn prepare(mixer: &mut AudioController) -> Result<Self> {
        let mut clips = [mixer.register(clip(Step)?)?; CUES.len()];
        for c in CUES.into_iter().skip(1) {
            clips[c as usize] = mixer.register(clip(c)?)?;
        }
        let rain = mixer.play(
            clips[Shower as usize],
            Play {
                gain: 0.,
                bus: BusId::AMBIENCE,
                looping: true,
                ..Default::default()
            },
        )?;
        Ok(Self {
            clips,
            rain,
            last: [0.; 2],
            step: 0,
            hoof: 0,
        })
    }

    pub fn step(&mut self, mixer: &mut AudioController, game: &Game) -> Result<()> {
        while mixer.poll().is_some() {}
        let h = &game.hunter;
        let mut emit = |c: Cue, gain, pan, speed| -> Result<()> {
            mixer.play(
                self.clips[c as usize],
                Play {
                    kind: c as u32,
                    gain,
                    pan,
                    speed,
                    ..Default::default()
                },
            )?;
            Ok(())
        };
        let stride = (h.gait / PI) as u32;
        if self.step != stride && stride > 0 {
            let d = h.feet - game.trail.destination(Chapter::Crossing);
            let deck = d.x().abs() < 9.5 && d.z().abs() < 1.72 && d.y().abs() < 0.18;
            let s = if stride.is_multiple_of(2) { -1. } else { 1. };
            emit(
                if deck { Timber } else { Step },
                0.19,
                s * 0.13,
                1. + s * 0.048,
            )?;
        }
        self.step = stride;
        if h.release == BOW_COOLDOWN {
            emit(Bow, 0.58, -0.1, 1.)?;
        }
        if h.slash == SWING - 4 || h.dodge == EVADE {
            emit(Swing, 0.47, 0.15, if h.dodge > 0 { 0.71 } else { 1.18 })?;
        }
        if h.hurt == 78 {
            emit(Strike, 0.82, 0., 0.71)?;
        }
        if let Some((hit, p, ttl)) = game.feedback
            && ttl == hit.duration()
        {
            let cue = match hit {
                Hit::Guard | Hit::Sealed => Parry,
                Hit::Cleanse => Cleanse,
                _ => Strike,
            };
            let [gain, pan] = direction(game, p);
            emit(cue, 0.66 * gain, pan, 1.)?;
        }
        let mut rain = [0., 0.];
        if let Some(e) = game.foes.first().filter(|e| e.kind == Kind::Hart) {
            let [gain, pan] = direction(game, e.feet);
            let hoof = (e.gait / PI) as u32;
            if self.hoof != hoof && hoof > 0 && gain > 0. {
                emit(
                    Hoof,
                    gain * 0.48,
                    pan,
                    if hoof.is_multiple_of(2) { 0.88 } else { 1. },
                )?;
            }
            self.hoof = hoof;
            if gain > 0. && spread(game) < 1. {
                let local = 1. - spread(game);
                rain = [0.51 * gain * local, pan * local];
            }
        }
        if rain != self.last {
            mixer.gain(self.rain, rain[0], RATE / 16)?;
            mixer.pan(self.rain, rain[1])?;
            self.last = rain;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko::audio::AudioConfig;

    #[test]
    fn rain_follows_the_stag_and_fades_into_the_valley() {
        use crate::{combat::Enemy, rehearsal::CLEAR};
        let (mut c, mut renderer) = AudioController::new(AudioConfig::default()).unwrap();
        let mut f = Foley::prepare(&mut c).unwrap();
        let mut g = Game::new(&CLEAR).unwrap();
        let offset = g.view.axes()[0] * 9.;
        g.foes[0] = Enemy::new(Kind::Hart, g.hunter.feet + offset, 0.);
        let mut frames = [[0.; 2]; 800];
        for (side, expected) in [(1., 1.), (-1., -1.)] {
            g.foes[0].feet = g.hunter.feet + offset * side;
            f.step(&mut c, &g).unwrap();
            assert!(f.last[1] * expected > 0.8);
            let mut level = [0., 0.];
            for _ in 0..8 {
                renderer.render(&mut frames);
                for [l, r] in frames {
                    level[0] += l * l;
                    level[1] += r * r;
                }
            }
            assert!((level[1] - level[0]) * expected > 0.);
        }
        g.chapter = Chapter::Rain;
        g.elapsed = 132;
        f.step(&mut c, &g).unwrap();
        assert_eq!(f.last, [0., 0.]);
    }

    #[test]
    fn prepared_sounds_render_and_reclaim_across_many_more_steps_than_voices() {
        let (mut c, mut renderer) = AudioController::new(AudioConfig::default()).unwrap();
        let f = Foley::prepare(&mut c).unwrap();
        let mut frames = [[0.; 2]; 800];
        for cue in CUES.into_iter().cycle().take(600) {
            c.play(
                f.clips[cue as usize],
                Play {
                    gain: 0.25,
                    ..Play::default()
                },
            )
            .unwrap();
            for _ in 0..6 {
                renderer.render(&mut frames);
                assert!(
                    frames
                        .iter()
                        .flatten()
                        .all(|x| x.is_finite() && x.abs() < 1.)
                );
                while c.poll().is_some() {}
            }
        }
        for _ in 0..125 {
            renderer.render(&mut frames);
            while c.poll().is_some() {}
        }
        assert_eq!(c.voices().count(), 1);
        assert_eq!(c.stats().rejected, 0);
    }
}
