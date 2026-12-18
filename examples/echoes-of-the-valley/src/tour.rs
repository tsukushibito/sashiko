//! Deterministic input source for both the window and the CPU-only executable.
use crate::{Game, Input, Progress, route::Pilot, valley::Layout};
use sashiko::{app::Replay, save::SaveData};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Write},
    num::NonZeroU32,
    path::PathBuf,
};

/// Input timing depends on the colliders installed in the starting world.
/// Store authored placements, never runtime body IDs or local filesystem paths.
#[derive(Default, Serialize, Deserialize)]
struct Start {
    #[serde(flatten)]
    progress: Progress,
    #[serde(default)]
    weather: crate::weather::Playback,
    layout: Layout,
    #[serde(default)]
    world_revision: Option<sashiko::asset::Digest>,
}

impl Start {
    fn restore(&self, game: &mut Game, require_current: bool) -> io::Result<()> {
        self.layout.validate()?;
        self.weather.validate()?;
        let world = game.world.layout();
        if self.world_revision != world.landscape.as_ref().map(|l| l.revision) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "replay requires the recorded world generation",
            ));
        }
        let layout = self.layout.clone().with_landscape(world);
        if layout != *world {
            if require_current {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "layout differs from the recording; omit --layout to use the embedded placements",
                ));
            }
            game.world.set_layout(layout).map_err(io::Error::other)?;
        }
        game.weather = crate::weather::ValleyWeather::new(self.weather);
        Ok(())
    }
}

enum Mode {
    Drive(Pilot),
    Record(Pilot, PathBuf, Replay<Start, Input>),
    Play(Replay<Start, Input>),
}

pub struct Tour {
    mode: Mode,
    pending: Option<(u64, Input)>,
}

impl Tour {
    pub fn from_args(game: &mut Game) -> io::Result<Self> {
        let args: Vec<_> = std::env::args_os().collect();
        let path = |key: &str| {
            args.windows(2)
                .find(|w| w[0] == key)
                .map(|w| PathBuf::from(&w[1]))
        };
        let mut pilot = Pilot::default();
        pilot.east_first = args.iter().any(|a| a == "--east-first");
        let rate = NonZeroU32::new(60).unwrap();
        let mode = match (path("--record"), path("--replay")) {
            (None, None) => Mode::Drive(pilot),
            (Some(file), None) => Mode::Record(
                pilot,
                file,
                Replay::new(
                    Start {
                        progress: game.progress,
                        weather: game.weather.playback(),
                        layout: game.world.layout().clone(),
                        world_revision: game.world.layout().landscape.as_ref().map(|l| l.revision),
                    },
                    rate,
                    Vec::with_capacity(30000),
                ),
            ),
            (None, Some(file)) => {
                let tape = Replay::<Start, Input>::read(BufReader::new(File::open(file)?), rate)?;
                if let Some(plan) = crate::weather::Playback::parse(&args)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?
                    && plan != tape.initial.weather
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "weather differs from replay",
                    ));
                }
                if tape.initial.progress != Progress::default()
                    || tape.inputs.len() > 30000
                    || tape.inputs.iter().any(|i| {
                        i.look
                            .iter()
                            .chain(&i.walk)
                            .any(|x| !x.is_finite() || x.abs() > 2.)
                    })
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "invalid tour inputs",
                    ));
                }
                tape.initial
                    .restore(game, args.iter().any(|a| a == "--layout"))?;
                eprintln!("world replay (embedded layout)");
                Mode::Play(tape)
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "select record or replay",
                ));
            }
        };
        Ok(Self {
            mode,
            pending: None,
        })
    }

    pub fn step(&mut self, g: &Game) -> io::Result<Input> {
        // A floor can still be in flight. Never consume a second edge on retry.
        if let Some((tick, input)) = self.pending
            && g.clock == tick
        {
            return Ok(input);
        }
        if g.clock >= 30000 {
            return Err(io::Error::other("tour timed out"));
        }
        let input = match &mut self.mode {
            Mode::Drive(p) => p.step(g),
            Mode::Record(p, _, tape) => {
                let input = p.step(g);
                tape.inputs.push(input);
                input
            }
            Mode::Play(tape) => *tape
                .inputs
                .get(g.clock as usize)
                .ok_or_else(|| io::Error::other("tour ended before return"))?,
        };
        self.pending = Some((g.clock, input));
        Ok(input)
    }

    pub fn finish(self, game: &Game) -> io::Result<()> {
        if !game.progress.won {
            return Err(io::Error::other("tour did not return to camp"));
        }
        match self.mode {
            Mode::Record(_, file, tape) => {
                let mut output = BufWriter::new(File::create_new(file)?);
                serde_json::to_writer(&mut output, &tape)?;
                output.flush()
            }
            Mode::Play(tape) if game.clock as usize != tape.inputs.len() => {
                Err(io::Error::other("different finish tick"))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::valley::{Placed, Prop};

    #[test]
    fn input_recording_carries_the_collision_layout_and_checks_explicit_override() {
        let mut g = Game::new(Progress::default());
        let mut initial = Start::default();
        initial
            .layout
            .place(Placed {
                prop: Prop::Tree,
                x: 29,
                z: 192,
                scale: 2,
                turn: 1,
            })
            .unwrap();
        initial
            .layout
            .sculpt([30., 192.], 8., 2., crate::valley::Brush::Raise)
            .unwrap();
        let original = serde_json::to_vec(&initial).unwrap();
        let saved: Start = serde_json::from_slice(&original).unwrap();
        assert!(saved.restore(&mut g, true).is_err());
        assert!(g.world.layout().items().is_empty());
        saved.restore(&mut g, false).unwrap();
        assert_eq!(g.world.layout(), &initial.layout);
        saved.restore(&mut g, true).unwrap();
        assert!(
            serde_json::from_value::<Start>(serde_json::to_value(Progress::default()).unwrap())
                .is_err()
        );
    }
}
