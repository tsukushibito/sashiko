//! Inputs and capture schedule for the private decay experiment.
use crate::{Result, reduce::PROBES};
use std::{collections::BTreeSet, env};

pub const EXTRA: usize = PROBES as usize * (64 + 32) * 5 * 4;
pub const TRACE: u64 = PROBES as u64 * 32 * 5 * 4;

pub struct Study {
    pub start: u32,
    pub end: u32,
    pub off: u32,
    pub on: u32,
    pub oracle: bool,
    pub trace: bool,
    pub indirect: bool,
    pub frames: BTreeSet<u32>,
    mode: u32,
    duration: u32,
    scope: u32,
}

fn number(key: &str) -> Result<u32> {
    Ok(env::var(format!("DECAY_{key}"))?.parse()?)
}

impl Study {
    pub fn scope_enabled(&self) -> bool {
        self.scope != 0
    }

    pub fn load() -> Result<Self> {
        let s = Self {
            start: number("START")?,
            end: number("END")?,
            off: number("OFF")?,
            on: number("ON")?,
            oracle: number("ORACLE")? == 1,
            trace: number("TRACE")? == 1,
            indirect: number("INDIRECT")? == 1,
            mode: number("MODE")?,
            duration: number("DURATION")?,
            scope: number("SCOPE")?,
            frames: env::var("DECAY_FRAMES")?
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::parse)
                .collect::<std::result::Result<_, _>>()?,
        };
        if !matches!(s.start, 0 | 180)
            || s.end <= s.start
            || s.off > s.on
            || s.mode > 7
            || s.scope > 2
            || s.duration == 0
            || s.frames.iter().any(|&i| i < s.start || i >= s.end)
            || (s.trace && !(1..=3).contains(&s.mode))
        {
            return Err("invalid decay capture parameters".into());
        }
        Ok(s)
    }

    pub fn initialize(&self, bytes: &mut [u8]) {
        let values = [
            self.start,
            self.duration,
            self.scope,
            self.mode,
            self.oracle as u32,
            self.trace as u32,
            0,
            0,
            0,
        ];
        for (word, value) in bytes[180 * 4..189 * 4].chunks_exact_mut(4).zip(values) {
            word.copy_from_slice(&value.to_le_bytes());
        }
    }
}
