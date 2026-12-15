use super::{Bank, Result};
use crate::{
    Game, Phase, Progress, Sound,
    valley::{ARENA, BELLS, MELODY, at},
};
use sashiko::{
    audio::{AudioController, AudioEmitter, AudioError, AudioListener, BusId, ClipId, Play, Space},
    math::{Pose3, Rotation3, Vec3},
};

const OWNER: u64 = 1;

#[derive(Default)]
struct Motion {
    last: Option<Vec3>,
    air: u32,
    feet: [usize; 2],
    rolls: usize,
    pulses: usize,
}

pub(super) struct Foley {
    steps: [[ClipId; 6]; 3],
    rolls: [ClipId; 3],
    notes: [ClipId; 3],
    echo: [ClipId; 2],
    leap: ClipId,
    land: ClipId,
    warning: ClipId,
    strike: ClipId,
    hurt: ClipId,
    passage: ClipId,
    award: ClipId,
    seal: ClipId,
    release: ClipId,
    relic: ClipId,
    finale: ClipId,
    miss: ClipId,
    #[cfg(all(windows, feature = "desktop"))]
    ui: [ClipId; 3],
    motion: Motion,
}

fn fire(m: &mut AudioController, clip: ClipId, params: Play) -> Result<()> {
    match m.play(clip, params) {
        Ok(_) | Err(AudioError::Throttled) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn gameplay() -> Play {
    Play {
        owner: OWNER,
        bus: BusId::GAMEPLAY,
        limit: 3,
        ..Default::default()
    }
}

fn world(pos: Vec3) -> Play {
    Play {
        emitter: AudioEmitter {
            space: Space::World,
            pose: Pose3::from_translation(pos),
            rolloff: 0.025,
            ..Default::default()
        },
        ..gameplay()
    }
}

fn ground(g: &Game, foot: Vec3) -> usize {
    if g.motion.support() == Some(g.world.lift.1) || g.near(ARENA, 29.) || g.near(BELLS[1], 17.) {
        return 2;
    }
    if let Some(map) = &g.world.layout().landscape
        && let Some(sample) = map.map.sample([foot.x(), foot.z()])
    {
        let dominant = map
            .map
            .materials()
            .iter()
            .enumerate()
            .max_by_key(|(index, _)| (sample.material(*index).unwrap_or(0.) * 1000.) as u32);
        return match dominant.map(|(_, name)| name.as_str()) {
            Some("rock") => 2,
            Some("forest" | "grass" | "snow") => 0,
            _ => 1,
        };
    }
    usize::from(foot.x() > -100.)
}

impl Foley {
    pub(super) fn prepare(b: &mut Bank<'_>) -> Result<Self> {
        Ok(Self {
            steps: [b.takes("grass")?, b.takes("grit")?, b.takes("rock")?],
            rolls: b.takes("dodge")?,
            notes: b.takes("stone")?,
            echo: b.takes("echo")?,
            leap: b.load("leap", None)?,
            land: b.load("land", None)?,
            warning: b.load("warning", None)?,
            strike: b.load("strike", None)?,
            hurt: b.load("hurt", None)?,
            passage: b.load("passage", None)?,
            award: b.load("award", None)?,
            seal: b.load("seal", None)?,
            release: b.load("release", None)?,
            relic: b.load("relic", None)?,
            finale: b.load("finale", None)?,
            miss: b.load("miss", None)?,
            #[cfg(all(windows, feature = "desktop"))]
            ui: [
                b.load("move", None)?,
                b.load("back", None)?,
                b.load("enter", None)?,
            ],
            motion: Motion::default(),
        })
    }

    #[cfg(all(windows, feature = "desktop"))]
    pub(super) fn reset(&mut self, m: &mut AudioController) -> Result<()> {
        self.motion = Motion::default();
        Ok(m.stop_owner(OWNER, 2400)?)
    }

    #[cfg(all(windows, feature = "desktop"))]
    pub(super) fn menu(&self, m: &mut AudioController, back: bool, moved: bool) -> Result<()> {
        let button = if moved {
            0
        } else if back {
            1
        } else {
            2
        };
        fire(
            m,
            self.ui[button],
            Play {
                bus: BusId::UI,
                interval: 2400,
                limit: 4,
                ..Default::default()
            },
        )
    }

    fn movement(&mut self, m: &mut AudioController, g: &Game) -> Result<()> {
        let state = &mut self.motion;
        let Some(last) = state.last.replace(g.player) else {
            return Ok(());
        };
        let delta = g.player - last;
        if g.motion.support().is_none() {
            if state.air == 0 && delta.y() > 0.045 {
                fire(m, self.leap, gameplay())?;
            }
            state.air = state.air.saturating_add(1);
        } else if std::mem::take(&mut state.air) > 12 {
            fire(m, self.land, gameplay())?;
            return Ok(());
        }
        if g.sound == Sound::Dodge {
            fire(m, self.rolls[state.rolls], gameplay())?;
            state.rolls = (state.rolls + 1) % self.rolls.len();
        } else if g.sound == Sound::Step
            && let Some(foot) = g.traveller.footprint
        {
            let (s, c) = g.traveller.heading().sin_cos();
            let right = (foot - g.player).dot(Vec3::new(c, 0., s)) > 0.;
            let side = usize::from(right);
            let index = state.feet[side];
            // Three different performances per foot. Vary the order for each side.
            state.feet[side] = (index + 1 + (g.clock % 11 < 5) as usize) % 3;
            let clip = self.steps[ground(g, foot)][side + index * 2];
            let speed = (delta.x().hypot(delta.z()) * 60. / 6.).clamp(0., 1.);
            fire(
                m,
                clip,
                Play {
                    pan: if right { 0.095 } else { -0.095 },
                    gain: 0.45 + speed * 0.4,
                    ..gameplay()
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn play(
        &mut self,
        m: &mut AudioController,
        g: &Game,
        before: Progress,
    ) -> Result<()> {
        self.movement(m, g)?;
        let shrine = g.near(BELLS[1], 32.) || g.tune > 0;
        // Keep this boundary identical to the sentinel simulation. Outside it
        // the phase timer is frozen, even on the first tick of a telegraph.
        let arena = before.unlocked() && before.seals < 3 && g.near(ARENA, crate::SENTINEL_RADIUS);
        if shrine || arena {
            m.listener(AudioListener {
                pose: Pose3::new(
                    g.player,
                    Rotation3::from_axis_angle(Vec3::Y, -g.yaw).unwrap(),
                ),
                ..Default::default()
            })?;
        }
        // The teaching phrase and the giant's timing survive other inputs on the
        // same tick. In particular, the last correct stone also raises Success.
        if g.tune > 0 && g.tune.is_multiple_of(36) {
            let note = MELODY[MELODY.len() - usize::from(g.tune / 36)];
            fire(m, self.notes[note], world(at(BELLS[note])))?;
        } else if let Sound::Note(i) = g.sound {
            fire(
                m,
                self.notes[i],
                if shrine {
                    world(at(BELLS[i]))
                } else {
                    gameplay()
                },
            )?;
        }
        let windup = arena && g.sentinel.phase == Phase::Windup && g.sentinel.ticks == 1;
        if windup {
            fire(
                m,
                self.warning,
                Play {
                    bus: BusId::WARNING,
                    priority: 255,
                    ..world(g.sentinel.pos)
                },
            )?;
        }
        if arena && g.sentinel.phase == Phase::Exposed && g.sentinel.ticks == 0 {
            fire(m, self.strike, world(g.sentinel.pos))?;
        }
        match g.sound {
            Sound::Quiet | Sound::Step | Sound::Dodge | Sound::Note(_) => Ok(()),
            Sound::Warning if windup => Ok(()),
            Sound::Warning if before.checkpoint != g.progress.checkpoint => fire(
                m,
                self.passage,
                Play {
                    gain: 0.48,
                    ..world(g.sentinel.pos)
                },
            ),
            Sound::Echo | Sound::Warning => {
                let index = self.motion.pulses;
                self.motion.pulses = 1 - index;
                fire(m, self.echo[index], gameplay())
            }
            Sound::Success if !before.bridge && g.progress.bridge => {
                let i = MELODY[MELODY.len() - 1];
                fire(m, self.notes[i], world(at(BELLS[i])))?;
                fire(
                    m,
                    self.passage,
                    Play {
                        at: m.clock() + 21_600,
                        gain: 0.68,
                        ..gameplay()
                    },
                )
            }
            Sound::Success => {
                let next = g.progress;
                let id = if next.seals != before.seals {
                    if next.seals == 3 {
                        self.release
                    } else {
                        self.seal
                    }
                } else if next.relic != before.relic {
                    fire(
                        m,
                        self.passage,
                        Play {
                            gain: 0.42,
                            ..gameplay()
                        },
                    )?;
                    self.relic
                } else {
                    self.award
                };
                fire(m, id, gameplay())
            }
            Sound::Hurt => fire(m, self.hurt, gameplay()),
            Sound::Miss => fire(
                m,
                self.miss,
                Play {
                    interval: 7_200,
                    ..gameplay()
                },
            ),
            Sound::Finale => fire(m, self.finale, gameplay()),
        }
    }
}
