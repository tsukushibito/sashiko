//! Wire format shared by the Tk client and command line.
use crate::Result;
use sashiko_audio::{Asset, AudioClip, BusId, Loading, MixGraph, MixSnapshot, Play, WaveEdit};
use serde::Deserialize;
use std::{
    fs::File,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Audio,
    Graph,
    Configure {
        graph: MixGraph,
    },
    Devices,
    Mix {
        levels: MixSnapshot,
    },
    Stop {
        fade: Option<u32>,
    },
    Pause {
        paused: bool,
    },
    Seek {
        frame: u64,
    },
    Play {
        #[serde(flatten)]
        source: Source,
        device: Option<String>,
        #[serde(rename = "loop", default)]
        looping: bool,
    },
    Wave(Source),
    Verify(Source),
    Export {
        #[serde(flatten)]
        source: Source,
        out: PathBuf,
    },
}

#[derive(Deserialize)]
pub struct Source {
    pub path: PathBuf,
    edit: Option<WaveEdit>,
    bus: Option<BusId>,
    speed: Option<f32>,
    #[serde(default)]
    pitch: f32,
    #[serde(default)]
    fade: u32,
}

pub const PREVIEW: u64 = 1;

impl Source {
    pub fn prepare(&self, offline: bool) -> Result<(AudioClip, Play)> {
        let mut clip = load(&self.path, offline || self.edit.is_some())?;
        if let Some(edit) = self.edit {
            clip = clip.edited(edit)?;
        }
        let play = Play {
            owner: PREVIEW,
            bus: self.bus.unwrap_or(BusId::MUSIC),
            fade_in: self.fade,
            speed: self.speed.unwrap_or(1.),
            semitones: self.pitch,
            ..Default::default()
        };
        Ok((clip, play))
    }
}

fn load(path: &Path, offline: bool) -> Result<AudioClip> {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("wav"))
    {
        return Ok(AudioClip::from_wav(File::open(path)?)?);
    }
    let mut a: Asset = serde_json::from_reader(File::open(path)?)?;
    a.validate()?;
    let file = File::open(path.with_file_name(&a.file))?;
    if offline {
        a.mode = Loading::Resident
    }
    Ok(a.load(file)?)
}
