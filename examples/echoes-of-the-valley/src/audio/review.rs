//! Render the real route at maximum player volume, independent of host timing.
use super::{Music, Result};
use crate::{Game, Progress, Sound};
use hound::{SampleFormat, WavSpec, WavWriter};
use sashiko::audio::{AudioRenderer, RATE};
use std::{fs::File, io::BufWriter, path::Path};

pub(crate) struct Bounce {
    sound: Music,
    renderer: AudioRenderer,
    file: WavWriter<BufWriter<File>>,
    peak: f32,
}

impl Bounce {
    pub(crate) fn new(root: &Path, output: &Path) -> Result<Self> {
        let (sound, renderer) = Music::prepare(10, root)?;
        let file = WavWriter::new(
            BufWriter::new(File::create_new(output)?),
            WavSpec {
                channels: 2,
                sample_rate: RATE,
                bits_per_sample: 32,
                sample_format: SampleFormat::Float,
            },
        )?;
        Ok(Self {
            sound,
            renderer,
            file,
            peak: 0.,
        })
    }

    pub(crate) fn tick(&mut self, g: &Game, previous: Progress) -> Result<()> {
        let old = self.sound.score.scene;
        self.sound.play(g, previous)?;
        let scene = self.sound.score.scene;
        if scene != old || !matches!(g.sound, Sound::Quiet | Sound::Step) {
            println!(
                "mix {} {:.3} {scene:?} {:?}",
                g.clock,
                (g.clock - 1) as f64 / 60.,
                g.sound
            );
        }
        self.sound.offline_stream(g.player, g.world.streams())?;
        self.render()
    }

    fn render(&mut self) -> Result<()> {
        let mut frames = [[0.; 2]; RATE as usize / 60];
        self.renderer.render(&mut frames);
        for frame in frames {
            for s in frame {
                if !s.is_finite() || s.abs() >= 1. {
                    return Err(
                        format!("invalid output near frame {}", self.file.duration()).into(),
                    );
                }
                self.peak = self.peak.max(s.abs());
                self.file.write_sample(s)?;
            }
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        for _ in 0..7 * 60 {
            self.render()?;
        }
        let stats = self.sound.mixer.stats();
        println!("mix peak={} {stats:?}", self.peak);
        self.file.finalize()?;
        if self.peak < 0.01
            || stats.underruns != 0
            || stats.missed_starts != 0
            || stats.rejected != 0
        {
            return Err("invalid or incomplete route audio".into());
        }
        Ok(())
    }
}
