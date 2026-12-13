//! Messages sent across the single-producer queues and the corresponding notices.
use crate::{AudioClip, AudioEmitter, AudioListener, BusId, Play, VoiceId, config, mix};
use sashiko_math::Vec3;
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum End {
    Finished,
    Stopped,
    StreamError,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct AudioEvent {
    pub id: VoiceId,
    pub owner: u64,
    pub reason: End,
    pub frame: u64,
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

pub(crate) enum Command {
    Play(VoiceId, Arc<AudioClip>, Play),
    Voice(VoiceId, Edit),
    Owner(u64, u32),
    Snapshot([f32; mix::MAX], u32),
    Listener(AudioListener),
    Pause(bool),
    Bus(BusId, f32, u32),
}
#[derive(Clone, Copy)]
pub(crate) enum Edit {
    Pause(bool),
    Stop(u32),
    StopAt(u64, u32),
    Seek(u64),
    Gain(f32, u32),
    Pan(f32),
    Rate(f32, f32),
    Move(AudioEmitter),
}
pub(crate) type Return = (AudioEvent, Arc<AudioClip>);

impl Edit {
    /// Check only incoming parameters. Seek also needs the registered clip length.
    pub(crate) fn valid(self) -> bool {
        match self {
            Self::Move(emitter) => emitter.valid(),
            Self::Gain(gain, _) => config::GAIN.contains(&gain),
            Self::Pan(pan) => config::PAN.contains(&pan),
            Self::Rate(speed, pitch) => {
                config::SPEED.contains(&speed) && config::SEMITONES.contains(&pitch)
            }
            Self::Pause(_) | Self::Stop(_) | Self::StopAt(..) | Self::Seek(_) => true,
        }
    }

    /// Keep the control and rendering sides' requested parameters in sync.
    pub(crate) fn update_parameters(self, play: &mut Play) {
        match self {
            Self::Move(emitter) => play.emitter = emitter,
            Self::Gain(gain, _) => play.gain = gain,
            Self::Pan(pan) => play.pan = pan,
            Self::Rate(speed, semitones) => {
                play.speed = speed;
                play.semitones = semitones;
            }
            Self::Pause(_) | Self::Stop(_) | Self::StopAt(..) | Self::Seek(_) => {}
        }
    }
}
