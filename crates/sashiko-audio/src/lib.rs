//! Game-controlled stereo audio. Schedule on the 48 kHz clock. Seek and position use source frames. A frame contains both channels.
//! Drive one renderer from either a device callback or an offline host.
//!
//! ```
//! use sashiko_audio::*;
//! # fn main() -> std::result::Result<(), AudioError> {
//! let (mut game, mut renderer) = AudioController::new(AudioConfig::default())?;
//! let clip = game.register(AudioClip::mono(&[0., 0.2, 0.1, 0.], RATE)?)?;
//! let voice = game.play(clip, Play { at: 16, bus: BusId::UI, ..Play::default() })?;
//! let mut stereo = [[0.; 2]; 128];
//! renderer.render(&mut stereo);
//! assert_eq!(game.poll_start().unwrap().frame, 16);
//! assert_eq!(game.poll().unwrap().id, voice);
//! game.unload(clip)?;
//! # Ok(()) }
//! ```

mod asset;
mod clip;
mod command;
mod config;
mod control;
mod mix;
mod music;
#[cfg(all(feature = "output", not(target_arch = "wasm32")))]
mod output;
mod render;
mod scene;
mod spatial;
mod status;
mod stretch;

pub use asset::{Asset, Loading, Packet, StreamPump};
pub use clip::AudioClip;
pub use command::{AudioEvent, End, StartNotice};
pub use config::{AudioConfig, BusId, ClipId, Play, VoiceId};
pub use control::AudioController;
pub use mix::{Bus, Effect, Level, MixGraph, MixSnapshot};
pub use music::MusicTransport;
#[cfg(all(feature = "output", not(target_arch = "wasm32")))]
pub use output::AudioOutput;
pub use render::AudioRenderer;
pub use scene::{SoundCue, Take, TickClock};
pub use spatial::{AudioEmitter, AudioListener, ReverbZone, Space};
#[cfg(feature = "metrics")]
pub use status::AudioMetrics;
pub use status::AudioStats;

pub const RATE: u32 = 48_000;
pub type Frame = [f32; 2];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioError {
    Invalid,
    QueueFull,
    VoiceLimit,
    ClipLimit,
    MemoryLimit,
    StaleVoice,
    StaleClip,
    InUse,
    StreamBusy,
    Throttled,
    Disconnected,
}
impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "audio: {self:?}")
    }
}
impl std::error::Error for AudioError {}
type Result<T> = std::result::Result<T, AudioError>;
