//! The same transport, cue choices and mixer run on the device and during a bounce.
mod ambient;
mod foley;
#[cfg(feature = "audio-review")]
mod review;
mod score;

use crate::{Game, Progress, streaming::Streams};
use ambient::Ambient;
use foley::Foley;
use sashiko::{
    audio::{
        Asset, AudioConfig, AudioController, AudioRenderer, BusId, ClipId, Effect, Loading,
        MixGraph, RATE,
    },
    math::Vec3,
};
use score::Score;
use std::{fs, path::Path};

#[cfg(feature = "audio-review")]
pub(crate) use review::Bounce;
#[cfg(all(windows, feature = "desktop"))]
use sashiko::audio::AudioOutput;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Bank<'a> {
    mixer: &'a mut AudioController,
    folder: &'a Path,
}

impl Bank<'_> {
    fn load(&mut self, name: &str, length: Option<u64>) -> Result<ClipId> {
        let file = self.folder.join(format!("{name}.json"));
        let index: Asset = serde_json::from_slice(
            &fs::read(&file)
                .map_err(|e| format!("{}: {e} (run tools/echoes/prepare.py)", file.display()))?,
        )?;
        let valid = match length {
            Some(n) => index.frames == n && index.region == Some([0, n]),
            None => index.frames <= 8 * u64::from(RATE) && index.region.is_none(),
        };
        if !valid
            || index.id != name
            || index.mode != Loading::Resident
            || index.channels != 2
            || index.bits != 24
        {
            return Err(format!("unexpected Valley clip: {name}").into());
        }
        // The clip filename must be a hex digest before resolving it on disk.
        index.validate()?;
        let input = fs::File::open(self.folder.join(&index.file))?;
        let clip = index.load(input)?;
        Ok(self.mixer.register(clip)?)
    }

    fn takes<const N: usize>(&mut self, name: &str) -> Result<[ClipId; N]> {
        let mut result = Vec::with_capacity(N);
        for i in 0..N {
            result.push(self.load(&format!("{name}{i}"), None)?);
        }
        Ok(result.try_into().expect("fixed take count"))
    }
}

pub(crate) struct Music {
    mixer: AudioController,
    #[cfg(all(windows, feature = "desktop"))]
    output: Option<AudioOutput>,
    score: Score,
    sounds: Foley,
    ambient: Ambient,
}

impl Music {
    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn open(volume: u8, root: &Path) -> Result<Self> {
        let (mut music, renderer) = Self::prepare(volume, root)?;
        let mut output = AudioOutput::new(renderer);
        output.connect(None)?;
        music.output = Some(output);
        Ok(music)
    }

    pub(crate) fn prepare(volume: u8, root: &Path) -> Result<(Self, AudioRenderer)> {
        // Resident stems cannot drift relative to one another on a decoder underrun.
        let mut graph = MixGraph::default();
        graph.0[BusId::MUSIC.0].effects.push(Effect::Duck {
            source: BusId::WARNING,
            amount: 0.42,
        });
        let (mut mixer, r) = AudioController::with_mix(
            AudioConfig {
                memory_bytes: 192 << 20,
                ..Default::default()
            },
            &graph,
        )?;
        let mut bank = Bank {
            mixer: &mut mixer,
            folder: &root.join("audio"),
        };
        let score = Score::prepare(&mut bank)?;
        let sounds = Foley::prepare(&mut bank)?;
        mixer.set_bus(BusId::MASTER, f32::from(volume) * 0.1, 0)?;
        Ok((
            Self {
                mixer,
                sounds,
                score,
                ambient: Ambient::new(root)?,
                #[cfg(all(windows, feature = "desktop"))]
                output: None,
            },
            r,
        ))
    }

    #[cfg(any(feature = "audio-review", all(feature = "qa", feature = "capture")))]
    pub(crate) fn offline_stream(&mut self, p: Vec3, streams: &Streams) -> Result<()> {
        self.ambient.settle(&mut self.mixer, p, streams)
    }

    #[cfg(all(windows, feature = "desktop"))]
    pub(crate) fn stream(&mut self, p: Vec3, streams: &Streams) -> Result<()> {
        if let Some(out) = &mut self.output
            && out.disconnected()
        {
            out.connect(None)?;
        }
        self.ambient
            .update(&mut self.mixer, crate::valley::id(p), streams)
    }

    #[cfg(feature = "capture")]
    pub(crate) fn report(&self) {
        self.ambient.report();
        println!("soundtrack {:?}", self.mixer.stats());
    }

    pub(crate) fn play(&mut self, g: &Game, before: Progress) -> Result<()> {
        self.collect();
        self.score.update(&mut self.mixer, g)?;
        self.sounds.play(&mut self.mixer, g, before)
    }

    fn collect(&mut self) {
        while self.mixer.poll().is_some() {}
        while self.mixer.poll_start().is_some() {}
    }
}

#[cfg(all(windows, feature = "desktop"))]
impl Music {
    /// Device loss must not end a play session. In offline review, the same
    /// failure invalidates the recording and must reach the caller.
    pub(crate) fn command(
        slot: &mut Option<Self>,
        action: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        if let Some(sound) = slot
            && let Err(e) = action(sound)
        {
            if sound.output.is_none() {
                return Err(e);
            }
            eprintln!("audio: {e}");
            *slot = None;
        }
        Ok(())
    }

    pub(crate) fn volume(&mut self, level: u8) -> Result<()> {
        Ok(self
            .mixer
            .set_bus(BusId::MASTER, f32::from(level) * 0.1, 480)?)
    }

    pub(crate) fn restart(&mut self, g: &Game) -> Result<()> {
        self.sounds.reset(&mut self.mixer)?;
        self.mixer.set_bus(BusId::MUSIC, 1., 7200)?;
        self.score.update(&mut self.mixer, g)
    }

    pub(crate) fn menu(&mut self, page: crate::menu::Page, back: bool, moved: bool) -> Result<()> {
        use crate::menu::Page;
        self.collect();
        if !moved {
            if page == Page::Title {
                self.score.enter(&mut self.mixer, score::Scene::Camp)?;
                self.sounds.reset(&mut self.mixer)?;
            }
            let gain = if matches!(page, Page::Pause | Page::Options | Page::Help) {
                0.54
            } else {
                1.
            };
            self.mixer.set_bus(BusId::MUSIC, gain, 7200)?;
        }
        self.sounds.menu(&mut self.mixer, back, moved)
    }
}

#[cfg(all(test, feature = "memory-profiling", feature = "audio-review"))]
mod tests {
    use super::*;
    use crate::{
        Phase, Sound,
        valley::{ARENA, BELLS, at},
    };
    use sashiko_heap::HeapSnapshot;

    #[test]
    #[ignore = "requires SASHIKO_VALLEY_ASSETS and --test-threads=1"]
    fn resident_cues_and_mixer_reuse_the_prepared_heap() -> Result<()> {
        let root = std::env::var_os("SASHIKO_VALLEY_ASSETS").ok_or("missing cooked assets")?;
        let (mut music, mut renderer) = Music::prepare(10, Path::new(&root))?;
        let mut g = Game::new(Progress::default());
        // The global allocator includes the terrain worker. Drain all initial
        // prefetch requests before measuring the resident mixer.
        let here = crate::valley::id(g.player);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::iter::once(here)
            .chain(g.world.priority(g.player).ordered(here))
            .filter(|&r| crate::valley::in_bounds(r))
            .any(|r| !g.world.active(r))
        {
            g.world.update(g.player, 0);
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        music.offline_stream(g.player, g.world.streams())?;
        let mut block = [[0.; 2]; RATE as usize / 60];
        music.play(&g, g.progress)?;
        renderer.render(&mut block);
        // No region changes or simulation in this interval. Include the return
        // of finished voices, virtual stems, listener edits and area transitions.
        let begin = HeapSnapshot::now();
        for i in 0..1200 {
            let before = g.progress;
            g.clock += 1;
            g.sound = Sound::Quiet;
            match i {
                0 => g.player = Vec3::ZERO,
                70 => {
                    g.player = at(BELLS[1]);
                    g.tune = 180;
                }
                71..=250 => g.tune -= 1,
                253 => {
                    g.progress.bridge = true;
                    g.sound = Sound::Success;
                }
                304 => {
                    g.player = at(ARENA);
                    for j in 0..3 {
                        g.progress.blooms.award(j);
                    }
                    g.progress.canyon = true;
                }
                360 => {
                    g.sentinel.phase = Phase::Windup;
                    g.sentinel.ticks = 1;
                }
                361 => g.sentinel.ticks = 2,
                412 => g.sound = Sound::Dodge,
                424 => {
                    g.sentinel.phase = Phase::Exposed;
                    g.sentinel.ticks = 0;
                }
                425 => g.sentinel.ticks = 1,
                438 => {
                    g.progress.seals = 3;
                    g.sound = Sound::Success;
                }
                700 => {
                    g.progress.won = true;
                    g.sound = Sound::Finale;
                }
                _ => {}
            }
            music.play(&g, before)?;
            music
                .ambient
                .update(&mut music.mixer, here, g.world.streams())?;
            renderer.render(&mut block);
        }
        let delta = HeapSnapshot::now().since(begin);
        let stats = music.mixer.stats();
        println!("resident audio {delta:?} {stats:?}");
        assert!(delta.is_allocation_free());
        assert_eq!(stats.rejected, 0);
        assert_eq!(stats.active, 4);
        Ok(())
    }
}
