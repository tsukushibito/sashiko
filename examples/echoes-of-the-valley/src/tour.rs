//! Deterministic input source for both the window and the CPU-only executable.
use echoes_of_the_valley::{Game, Input, Progress, route::Pilot};
use sashiko::app::Replay;
use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Write},
    num::NonZeroU32,
    path::PathBuf,
};

enum Mode {
    Drive(Pilot),
    Record(Pilot, PathBuf, Replay<Progress, Input>),
    Play(Replay<Progress, Input>),
}

pub struct Tour {
    mode: Mode,
    pending: Option<(u64, Input)>,
}

impl Tour {
    pub fn from_args() -> io::Result<Self> {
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
                Replay::new(Progress::default(), rate, Vec::with_capacity(30000)),
            ),
            (None, Some(file)) => {
                let tape = Replay::<Progress, Input>::read(
                    BufReader::new(File::open(file)?),
                    || Ok(Progress::default()),
                    rate,
                )?;
                if tape.initial != Progress::default()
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
